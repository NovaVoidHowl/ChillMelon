use crate::Status;
use chillmelon_core::{
  CatalogueMatch, CatalogueRefreshError, CatalogueRefreshState, ConfigurationError,
  ConfigurationStore, ConfigurationStoreError, InstalledDllLocation, InstalledModInspection,
  RemoteFetchError, discover_installed_mods, mod_state, read_catalogue_cache,
  validate_game_directory,
};
use iced::widget::{button, column, scrollable, text};
use iced::{Element, Task};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct State {
  pub status: Status,
  id: Option<String>,
  path: Option<PathBuf>,
  request: u64,
  report: String,
}

#[derive(Clone, Debug)]
pub enum Message {
  Status(Status),
  Scan,
  Finished(u64, Result<String, String>),
}

impl State {
  pub fn update(&mut self, message: Message, id: Option<&str>) -> Task<Message> {
    self.update_with_path(message, id, None)
  }

  fn matches(&self, id: Option<&str>, path: Option<&Path>) -> bool {
    self.id.as_deref() == id && self.path.as_deref() == path
  }

  pub fn update_with_path(
    &mut self,
    message: Message,
    id: Option<&str>,
    path: Option<&Path>,
  ) -> Task<Message> {
    match message {
      Message::Finished(request, result) => {
        if request != self.request || self.status != Status::Loading {
          return Task::none();
        }
        if !self.matches(id, path) {
          self.status = Status::Empty;
        } else {
          self.status = match result {
            Ok(report) => {
              self.report = report;
              Status::Ready
            }
            Err(error) => Status::Error(error),
          };
        }
      }
      message => {
        self.request += 1;
        self.id = id.map(str::to_owned);
        self.path = path.map(Path::to_owned);
        self.report.clear();
        if let Message::Status(status) = message {
          self.status = status;
        } else if path.is_none() && id.is_none() {
          self.status = Status::Empty;
        } else {
          self.status = Status::Loading;
          let request = self.request;
          let id = self.id.clone();
          let path = self.path.clone();
          return Task::perform(
            async move {
              let store = ConfigurationStore::for_current_user();
              scan(
                store.as_ref().map_err(ToString::to_string),
                id.as_deref(),
                path.as_deref(),
              )
            },
            move |result| Message::Finished(request, result),
          );
        }
      }
    }
    Task::none()
  }

  pub fn view<'a>(&'a self, id: Option<&'a str>) -> Element<'a, Message> {
    self.view_with_path(id, None)
  }

  pub fn view_with_path<'a>(
    &'a self,
    id: Option<&'a str>,
    path: Option<&Path>,
  ) -> Element<'a, Message> {
    let heading = text("Installed Mods").size(28);
    let Some(target) = path
      .map(|p| p.display().to_string())
      .or_else(|| id.map(str::to_owned))
    else {
      return column![
        heading,
        text("No installation selected. Choose one in Installations.")
      ]
      .spacing(16)
      .into();
    };
    let status = if self.matches(id, path) {
      &self.status
    } else {
      &Status::Empty
    };
    let body = match status {
      Status::Ready if !self.report.is_empty() => self.report.as_str(),
      _ => status.label("Scan this installation to list its DLLs."),
    };
    column![
      heading,
      text(target),
      button("Scan").on_press_maybe((*status != Status::Loading).then_some(Message::Scan)),
      scrollable(text(body)).height(iced::Fill),
    ]
    .spacing(12)
    .into()
  }
}

fn scan(
  store: Result<&ConfigurationStore, String>,
  id: Option<&str>,
  path: Option<&Path>,
) -> Result<String, String> {
  let settings = store.and_then(|store| match store.snapshot() {
    Ok(config) => Ok((store, Some(config))),
    Err(ConfigurationStoreError::Configuration(ConfigurationError::Missing { .. })) => {
      Ok((store, None))
    }
    Err(error) => Err(error.to_string()),
  });
  let root = match path {
    Some(path) => path,
    None => {
      let id = id.ok_or("No installation selected.")?;
      let (_, config) = settings.as_ref().map_err(Clone::clone)?;
      config
        .as_ref()
        .and_then(|config| {
          config
            .installations()
            .iter()
            .find(|item| item.id().to_string() == id)
        })
        .ok_or_else(|| format!("Unknown installation: {id}"))?
        .path()
    }
  };
  validate_game_directory(root).map_err(|error| format!("Invalid installation: {error}"))?;
  let cache = settings
    .as_ref()
    .map_err(Clone::clone)
    .and_then(|(store, config)| {
      let directory = store.catalogue_directory(config.as_ref());
      read_catalogue_cache(&directory.join("catalogue.json")).map_err(|error| error.to_string())
    });
  let refresh_error = CatalogueRefreshError::Fetch(RemoteFetchError::request("offline mode"));
  let (source, label) = match cache {
    Ok(snapshot) => {
      let seconds = snapshot
        .last_successful_refresh
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
      (
        CatalogueRefreshState::Stale {
          snapshot,
          refresh_error,
        },
        format!("Catalogue: stale (last refresh: {seconds} Unix seconds)."),
      )
    }
    Err(error) => (
      CatalogueRefreshState::Unavailable {
        refresh_error,
        cache_error: None,
      },
      format!("Catalogue unavailable: {error}"),
    ),
  };
  let discovery = discover_installed_mods(root, &[]);
  let state = mod_state(&discovery, &source);
  let mut lines = vec![root.display().to_string(), label];
  if state.files.is_empty() {
    lines.push("No DLLs found in scanned folders.".into());
  }
  for conflict in state.conflicts {
    lines.push(format!("Conflict: {}", conflict.name));
    for path in conflict.paths {
      lines.push(path.display().to_string());
    }
  }
  for issue in state.missing_locations {
    lines.push(format!(
      "Scan issue: {:?} — {}",
      issue.kind,
      issue.path.display()
    ));
  }
  for file in state.files {
    let location = match file.file.location {
      InstalledDllLocation::Mods | InstalledDllLocation::Plugins => "Active",
      InstalledDllLocation::ModsBroken | InstalledDllLocation::PluginsBroken => "Broken",
      InstalledDllLocation::ModsRetired | InstalledDllLocation::PluginsRetired => "Retired",
    };
    lines.push(format!(
      "\n{location} folder — {}",
      file.file.path.display()
    ));
    lines.push(describe(
      &file.file.inspection,
      file.identification.as_ref(),
    ));
    lines.push(match file.status {
      Some(status) => format!("Cached status: {status:?}"),
      None => "Cached status: unavailable".to_owned(),
    });
  }
  Ok(lines.join("\n"))
}

fn describe(
  inspection: &InstalledModInspection,
  identification: Option<&CatalogueMatch>,
) -> String {
  match inspection {
    InstalledModInspection::Unreadable { error } => format!("Unreadable: {error}"),
    InstalledModInspection::Malformed { error } => format!("Malformed: {error}"),
    InstalledModInspection::Unsupported { error } => format!("Unsupported: {error}"),
    InstalledModInspection::Recognised(found) => {
      let mut details = match identification {
        Some(CatalogueMatch::Unique { id }) => format!("Cached catalogue ID: {id}"),
        Some(CatalogueMatch::Ambiguous { ids }) => format!("Ambiguous catalogue IDs: {ids:?}"),
        _ => "Unknown catalogue ID".to_owned(),
      };
      for item in &found.metadata {
        details.push_str(&format!(
          "\n{} · {} · {}",
          item.name, item.version, item.author
        ));
      }
      details
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;

  #[test]
  fn inspection_keeps_metadata_and_distinct_failures() {
    use chillmelon_core::{MelonMetadata, RecognisedInstalledMod};
    let found = InstalledModInspection::Recognised(RecognisedInstalledMod {
      metadata: vec![MelonMetadata {
        name: "Test".into(),
        version: "nightly".into(),
        author: "Sam".into(),
      }],
      catalogue_id: None,
      catalogue_match: CatalogueMatch::Unmatched,
    });
    let ambiguous = CatalogueMatch::Ambiguous { ids: vec![3, 8] };
    let description = describe(&found, Some(&ambiguous));
    for part in ["Test", "nightly", "Sam", "Ambiguous", "3", "8"] {
      assert!(description.contains(part));
    }
    assert!(describe(&found, None).contains("Unknown"));
    for (inspection, label) in [
      (
        InstalledModInspection::Unreadable {
          error: "denied".into(),
        },
        "Unreadable",
      ),
      (
        InstalledModInspection::Unsupported {
          error: "format".into(),
        },
        "Unsupported",
      ),
    ] {
      assert!(describe(&inspection, None).contains(label));
    }
  }

  #[test]
  fn scan_uses_only_the_explicit_target() {
    let home = std::env::temp_dir().join(format!("chillmelon-gui-mods-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let store = ConfigurationStore::from_home(&home);
    store.setup().unwrap();
    let game = home.join("game");
    assert!(scan(Ok(&store), None, Some(&game)).is_err());
    fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
    fs::write(game.join("ChilloutVR.exe"), []).unwrap();
    fs::create_dir_all(game.join("Mods/Broken")).unwrap();
    fs::write(game.join("Mods/Broken/test.dll"), b"bad").unwrap();
    let game = game.canonicalize().unwrap();
    let direct = scan(Ok(&store), None, Some(&game)).unwrap();
    assert!(direct.contains("Malformed") && direct.contains("Broken"));
    assert!(direct.contains("Catalogue unavailable") && direct.contains("Missing"));
    assert!(direct.contains("Cached status: unavailable"));
    let id = store.add_installation("game", &game).unwrap();
    store.select_installation(id).unwrap();
    assert!(scan(Ok(&store), None, None).is_err());
    assert!(scan(Ok(&store), Some("wrong"), None).is_err());
    assert_eq!(
      scan(Ok(&store), Some(&id.to_string()), None).unwrap(),
      direct
    );
    let cache = store.catalogue_directory(None);
    fs::create_dir_all(&cache).unwrap();
    let mut fixture =
      include_str!("../../chillmelon-core/tests/fixtures/compiler_fixture.hex").lines();
    let mut dll = vec![0; fixture.next().unwrap().parse().unwrap()];
    for line in fixture {
      let (offset, hex) = line.split_once(':').unwrap();
      let offset = usize::from_str_radix(offset, 16).unwrap();
      for i in (0..hex.len()).step_by(2) {
        dll[offset + i / 2] = u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
      }
    }
    fs::create_dir_all(game.join("Plugins/Retired")).unwrap();
    fs::write(game.join("Plugins/Retired/old.dll"), &dll).unwrap();
    fs::write(game.join("Mods/new.dll"), &dll).unwrap();
    fs::write(cache.join("catalogue.json"), r#"{"last_successful_refresh_unix_seconds":1,
      "response":"[{\"_id\":7,\"category\":\"Test\",\"aliases\":[\"Compiled Fixture\"],\"versions\":[]}]"}"#).unwrap();
    let cached = scan(Ok(&store), None, Some(&game)).unwrap();
    for part in [
      "Catalogue: stale (last refresh: 1 Unix seconds).",
      "Conflict",
      "Retired",
      "2026.1-beta+local",
      "catalogue ID: 7",
    ] {
      assert!(cached.contains(part), "{cached}");
    }
    assert_eq!(cached.matches("Cached status: unavailable").count(), 3);

    let conflicting =
      include_str!("../../chillmelon-core/tests/fixtures/catalogue-optional-unknown.json")
        .replace("Synthetic Example Mod", "Compiled Fixture");
    let consistent = conflicting.replace(r#""approvalStatus": 3"#, r#""approvalStatus": 2"#);
    for (response, expected) in [(conflicting, "unavailable"), (consistent, "Broken")] {
      chillmelon_core::refresh_catalogue_with_fetcher_at(
        cache.join("catalogue.json"),
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(42),
        |url| match url {
          chillmelon_core::MOD_CATALOGUE_URL => Ok(response.clone()),
          _ => Ok(String::new()),
        },
      );
      let report = scan(Ok(&store), None, Some(&game)).unwrap();
      assert!(report.contains("last refresh: 42 Unix seconds"), "{report}");
      let matched = report.matches("Cached catalogue ID: 42").count();
      assert_eq!(matched, 2, "{report}");
      for row in report
        .split("\n\n")
        .filter(|row| row.contains("Cached catalogue ID: 42"))
      {
        assert!(row.contains(&format!("Cached status: {expected}")), "{row}");
      }
    }
    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn newer_path_scan_wins_even_when_the_id_is_unchanged() {
    let mut state = State::default();
    let first = Some(Path::new("first"));
    let second = Some(Path::new("second"));
    let _ = state.update_with_path(Message::Scan, None, first);
    let _ = state.update_with_path(Message::Scan, None, second);
    let _ = state.update_with_path(Message::Finished(1, Err("old".into())), None, second);
    assert_eq!(state.status, Status::Loading);
    let _ = state.update_with_path(Message::Finished(2, Ok("new".into())), None, second);
    assert_eq!(state.status, Status::Ready);
    assert_eq!(state.report, "new");
    assert!(!state.matches(None, first));
    let _ = state.view_with_path(None, second);
    let _ = state.update_with_path(Message::Scan, None, second);
    let _ = state.update_with_path(Message::Finished(3, Ok("late".into())), None, first);
    assert_eq!(state.status, Status::Empty);
    assert!(state.report.is_empty());
  }

  #[test]
  fn switched_target_discards_completion() {
    let mut state = State::default();
    let _ = state.update(Message::Scan, Some("first"));
    let _ = state.update(Message::Finished(1, Ok("old".into())), Some("second"));
    assert_eq!(state.status, Status::Empty);
    assert!(state.report.is_empty());
  }
}
