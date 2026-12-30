use crate::Status;
use chillmelon_core::{
  CatalogueCacheError, CatalogueMod, CatalogueRefreshOutcome, CatalogueRefreshState,
  CatalogueSnapshot, ConfigurationError, ConfigurationStore, ConfigurationStoreError,
  FlagListRefreshState, read_catalogue_cache, refresh_catalogue, validate_cache_directory,
};
use iced::widget::{button, column, row, scrollable, text, text_input};
use iced::{Element, Length, Task};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug)]
pub struct LoadedCatalogue {
  snapshot: CatalogueSnapshot,
  summary: String,
  flags: BTreeMap<i64, i32>,
}

#[derive(Clone, Debug)]
pub struct RefreshFailure {
  error: String,
  flags: BTreeMap<i64, i32>,
  flag_status: String,
}

impl From<String> for RefreshFailure {
  fn from(error: String) -> Self {
    Self {
      error,
      flags: BTreeMap::new(),
      flag_status: "Flags unknown".to_owned(),
    }
  }
}

#[derive(Default)]
pub struct State {
  pub status: Status,
  loaded: Option<LoadedCatalogue>,
  query: String,
  selected: Option<usize>,
}

#[derive(Clone, Debug)]
pub enum Message {
  Status(Status),
  Read,
  Refresh,
  Cached(Option<LoadedCatalogue>),
  RefreshFailed(RefreshFailure),
  Loaded(Result<LoadedCatalogue, String>),
  Search(String),
  Select(usize),
}

fn directory(store: &ConfigurationStore, writing: bool) -> Result<PathBuf, String> {
  let config = match store.snapshot() {
    Ok(config) => Some(config),
    Err(ConfigurationStoreError::Configuration(ConfigurationError::Missing { .. })) => None,
    Err(error) => return Err(format!("Catalogue settings unavailable: {error}")),
  };
  let dir = store.catalogue_directory(config.as_ref());
  if writing {
    validate_cache_directory(&dir, config.as_ref())?;
  }
  Ok(dir)
}

fn refresh(
  store: &ConfigurationStore,
  fetch: impl FnOnce(&Path) -> CatalogueRefreshOutcome,
) -> Result<LoadedCatalogue, RefreshFailure> {
  let dir = directory(store, true)?;
  let _guard = store
    .prepare_catalogue_directory(&dir)
    .map_err(|error| error.to_string())?;
  let result = fetch(&dir.join("catalogue.json"));
  let (flags, flag_status) = match result.flags {
    FlagListRefreshState::Fresh(flags) => (flags, "Flags fresh".to_owned()),
    FlagListRefreshState::Unavailable(error) => {
      (BTreeMap::new(), format!("Flags unavailable: {error}"))
    }
  };
  let (snapshot, source) = match result.catalogue {
    CatalogueRefreshState::Fresh(snapshot) => (snapshot, "Fresh catalogue".to_owned()),
    CatalogueRefreshState::Stale {
      snapshot,
      refresh_error,
    } => (
      snapshot,
      format!("Stale cache · Refresh failed: {refresh_error}"),
    ),
    CatalogueRefreshState::Unavailable {
      refresh_error,
      cache_error,
    } => {
      let mut message = format!("Catalogue refresh failed: {refresh_error}");
      if let Some(error) = cache_error {
        message.push_str(&format!(" · {error}"));
      }
      return Err(RefreshFailure {
        error: message,
        flags,
        flag_status,
      });
    }
  };
  Ok(LoadedCatalogue {
    summary: summary(&snapshot, &source, &flag_status),
    snapshot,
    flags,
  })
}

fn read(store: &ConfigurationStore) -> Result<LoadedCatalogue, String> {
  let path = directory(store, false)?.join("catalogue.json");
  let snapshot = read_catalogue_cache(&path).map_err(|error| {
    let reason = match &error {
      CatalogueCacheError::Io { source, .. } if source.kind() == ErrorKind::NotFound => "missing",
      CatalogueCacheError::Io { .. } => "unavailable",
      _ => "invalid",
    };
    format!("Catalogue cache {reason}: {error}")
  })?;
  Ok(LoadedCatalogue {
    summary: summary(&snapshot, "Stale cache", "Flags unknown"),
    snapshot,
    flags: BTreeMap::new(),
  })
}

fn matches_query(item: &CatalogueMod, query: &str) -> bool {
  query.is_empty()
    || query.parse::<i64>() == Ok(item.id)
    || item
      .name
      .iter()
      .chain(&item.aliases)
      .chain(item.versions.iter().map(|v| &v.name))
      .any(|name| name.to_lowercase().contains(query))
}

fn summary(snapshot: &CatalogueSnapshot, source: &str, flags: &str) -> String {
  let seconds = snapshot
    .last_successful_refresh
    .duration_since(UNIX_EPOCH)
    .unwrap_or_default()
    .as_secs();
  format!("{source} · Last successful refresh: {seconds} (Unix seconds) · {flags}")
}

fn details(item: &CatalogueMod) -> String {
  let mut lines = vec![format!("ID {} · {}", item.id, item.category)];
  if !item.aliases.is_empty() {
    lines.push(format!("Aliases: {}", item.aliases.join(", ")));
  }
  if item.versions.is_empty() {
    lines.push("No versions listed.".into());
  }
  for version in &item.versions {
    lines.push(format!(
      "\n{} {} · {:?}\nBy {}\n{}",
      version.name,
      version.mod_version,
      version.approval_status,
      version.author,
      version.description
    ));
  }
  lines.join("\n")
}

async fn run_refresh(
  work: impl FnOnce() -> Result<LoadedCatalogue, RefreshFailure> + Send + 'static,
) -> Result<LoadedCatalogue, RefreshFailure> {
  let (sender, receiver) = iced::futures::channel::oneshot::channel();
  std::thread::Builder::new()
    .name("catalogue-refresh".into())
    .spawn(move || {
      let _ = sender.send(work());
    })
    .map_err(|error| format!("Could not start catalogue refresh: {error}"))?;
  receiver
    .await
    .map_err(|_| "Catalogue refresh worker stopped unexpectedly".to_owned())?
}

fn refresh_task() -> Task<Message> {
  Task::perform(
    run_refresh(|| {
      let store = ConfigurationStore::for_current_user()
        .map_err(|error| format!("Catalogue settings unavailable: {error}"))?;
      refresh(&store, |path| refresh_catalogue(path))
    }),
    |result| match result {
      Ok(data) => Message::Loaded(Ok(data)),
      Err(error) => Message::RefreshFailed(error),
    },
  )
}

impl State {
  pub fn update(
    &mut self,
    message: Message,
    _selected_installation_id: Option<&str>,
  ) -> Task<Message> {
    match message {
      Message::Status(status) => self.status = status,
      Message::Read | Message::Refresh if self.status == Status::Loading => (),
      Message::Refresh if self.loaded.is_none() => {
        self.status = Status::Loading;
        return Task::perform(
          async {
            ConfigurationStore::for_current_user()
              .ok()
              .and_then(|store| read(&store).ok())
          },
          Message::Cached,
        );
      }
      Message::Cached(data) => {
        self.loaded = data;
        return refresh_task();
      }
      Message::Refresh => {
        self.status = Status::Loading;
        return refresh_task();
      }
      Message::Read => {
        self.status = Status::Loading;
        return Task::perform(
          async {
            let store = ConfigurationStore::for_current_user()
              .map_err(|error| format!("Catalogue settings unavailable: {error}"))?;
            read(&store)
          },
          Message::Loaded,
        );
      }
      Message::RefreshFailed(failure) => {
        if let Some(data) = &mut self.loaded {
          data.flags = failure.flags;
          data.summary = summary(&data.snapshot, "Stale catalogue", &failure.flag_status);
          self.status = Status::Error(failure.error);
        } else {
          self.status = Status::Error(format!("{} · {}", failure.error, failure.flag_status));
        }
      }
      Message::Loaded(result) => {
        self.selected = None;
        self.status = match &result {
          Ok(data) if data.snapshot.mods.is_empty() => Status::Empty,
          Ok(_) => Status::Ready,
          Err(error) => Status::Error(error.clone()),
        };
        self.loaded = result.ok();
      }
      Message::Search(query) => {
        self.query = query;
        self.selected = None;
      }
      Message::Select(index) => self.selected = Some(index),
    }
    Task::none()
  }

  fn results(&self) -> impl Iterator<Item = (usize, &CatalogueMod)> {
    let query = self.query.trim().to_lowercase();
    self
      .loaded
      .iter()
      .flat_map(|data| &data.snapshot.mods)
      .enumerate()
      .filter(move |(_, item)| matches_query(item, &query))
  }

  pub fn view<'a>(&'a self, _selected_installation_id: Option<&'a str>) -> Element<'a, Message> {
    let load = button("Read local cache")
      .on_press_maybe((self.status != Status::Loading).then_some(Message::Read));
    let refresh = button("Refresh")
      .on_press_maybe((self.status != Status::Loading).then_some(Message::Refresh));
    let mut page = column![row![text("Catalogue").size(28), load, refresh].spacing(16)].spacing(12);
    if matches!(self.status, Status::Loading | Status::Error(_)) {
      page = page.push(text(self.status.label("")));
      if self.loaded.is_none() {
        return page.into();
      }
    }
    let Some(data) = &self.loaded else {
      return page.push(text("Read the cache to browse offline.")).into();
    };
    let snapshot = &data.snapshot;
    page = page.push(text(&data.summary));
    if snapshot.mods.is_empty() {
      return page.push(text("The catalogue is empty.")).into();
    }
    page = page.push(text_input("Name, alias or ID", &self.query).on_input(Message::Search));
    let mut results = self.results().peekable();
    if results.peek().is_none() {
      return page.push(text("No matches.")).into();
    }
    let mut list = column![].spacing(6);
    for (index, item) in results {
      let name = item
        .name
        .as_deref()
        .or_else(|| item.versions.first().map(|v| v.name.as_str()))
        .unwrap_or("Unnamed mod");
      let marker = data
        .flags
        .get(&item.id)
        .map(|flag| format!(" · Flag {flag}"))
        .unwrap_or_default();
      list = list.push(
        button(text(format!("{name} · {}{marker}", item.id)))
          .width(Length::Fill)
          .on_press(Message::Select(index)),
      );
    }
    let detail = self
      .selected
      .and_then(|index| snapshot.mods.get(index))
      .map(details)
      .unwrap_or_else(|| "Select a mod for details.".into());
    page
      .push(
        row![
          scrollable(list).width(Length::Fill).height(Length::Fill),
          scrollable(text(detail))
            .width(Length::Fill)
            .height(Length::Fill),
        ]
        .spacing(16),
      )
      .into()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;

  #[test]
  fn blocked_refresh_allows_other_work_to_progress() {
    use iced::futures::{channel::oneshot, executor::block_on, future::join};
    use std::{sync::mpsc, time::Duration};

    let (started, ready) = oneshot::channel();
    let (release, blocked) = mpsc::channel();
    let refresh = run_refresh(move || {
      started.send(()).unwrap();
      blocked.recv_timeout(Duration::from_secs(5)).unwrap();
      Err("fake refresh completed".to_owned().into())
    });
    let other_work = async {
      ready.await.unwrap();
      release.send(()).unwrap();
    };

    let (result, ()) = block_on(join(refresh, other_work));
    assert_eq!(result.unwrap_err().error, "fake refresh completed");
  }

  #[test]
  fn refresh_keeps_the_last_good_snapshot_and_reports_flags_separately() {
    use chillmelon_core::{MOD_FLAG_LIST_URL, RemoteFetchError, refresh_catalogue_with_fetcher_at};
    let home = std::env::temp_dir().join(format!("chillmelon-refresh-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let store = ConfigurationStore::from_home(&home);
    let run = |seconds, mods: bool, flags: bool| {
      refresh(&store, |path| {
        refresh_catalogue_with_fetcher_at(
          path,
          UNIX_EPOCH + std::time::Duration::from_secs(seconds),
          |url| {
            if url == MOD_FLAG_LIST_URL {
              flags.then(|| r#"[{"_id":42,"flag":7}]"#.to_owned())
            } else {
              mods.then(|| {
                include_str!("../../chillmelon-core/tests/fixtures/catalogue-optional-unknown.json")
                  .to_owned()
              })
            }
            .ok_or_else(|| RemoteFetchError::request("offline"))
          },
        )
      })
    };
    let mut state = State::default();
    let _ = state.update(
      Message::RefreshFailed(run(1, false, false).unwrap_err()),
      None,
    );
    assert!(
      matches!(&state.status, Status::Error(e) if e.contains("offline") && e.contains("Flags unavailable"))
    );
    assert!(state.loaded.is_none());
    let _ = state.update(
      Message::RefreshFailed(run(2, false, true).unwrap_err()),
      None,
    );
    assert!(state.loaded.is_none());
    assert!(matches!(&state.status, Status::Error(e) if e.contains("Flags fresh")));
    let _ = state.update(Message::Loaded(Ok(run(123, true, false).unwrap())), None);
    assert_eq!(state.status, Status::Ready);
    let data = state.loaded.as_ref().unwrap();
    assert!(data.summary.contains("Fresh"));
    assert!(data.summary.contains("Flags unavailable"));
    assert_eq!(state.update(Message::Refresh, None).units(), 1);
    assert_eq!(state.status, Status::Loading);
    assert_eq!(state.update(Message::Refresh, None).units(), 0);
    assert_eq!(state.update(Message::Read, None).units(), 0);
    assert!(state.results().next().is_some());
    let _ = state.view(None);
    let _ = state.update(Message::Loaded(Ok(run(456, false, true).unwrap())), None);
    let data = state.loaded.as_ref().unwrap();
    assert!(data.summary.contains("Stale"));
    assert!(data.summary.contains("offline"));
    assert!(data.summary.contains("123"));
    assert_eq!(data.flags[&42], 7);
    assert!(state.results().any(|(_, item)| item.id == 42));
    let _ = state.view(None);
    let _ = state.update(Message::Loaded(read(&store)), None);
    let data = state.loaded.as_ref().unwrap();
    assert!(data.flags.is_empty());
    assert!(data.summary.contains("Flags unknown"));
    let mut first = State::default();
    assert_eq!(first.update(Message::Refresh, None).units(), 1);
    assert_eq!(
      first
        .update(Message::Cached(read(&store).ok()), None)
        .units(),
      1
    );
    assert_eq!(first.status, Status::Loading);
    assert!(first.results().any(|(_, item)| item.id == 42));
    let _ = first.view(None);
    let _ = state.update(Message::Loaded(Ok(run(789, true, true).unwrap())), None);
    assert_eq!(state.loaded.as_ref().unwrap().flags[&42], 7);
    fs::remove_file(store.catalogue_directory(None).join("catalogue.json")).unwrap();
    state.loaded.as_mut().unwrap().flags.insert(42, 99);
    let _ = state.update(
      Message::RefreshFailed(run(800, false, true).unwrap_err()),
      None,
    );
    let data = state.loaded.as_ref().unwrap();
    assert_eq!(data.flags[&42], 7);
    assert!(data.summary.contains("Stale") && data.summary.contains("789"));
    assert!(data.summary.contains("Flags fresh"));
    assert!(
      matches!(&state.status, Status::Error(e) if e.contains("offline") && !e.contains("Flags"))
    );
    let mut absent = State {
      loaded: state.loaded.clone(),
      ..State::default()
    };
    let _ = absent.update(
      Message::RefreshFailed(String::from("settings").into()),
      None,
    );
    let data = absent.loaded.unwrap();
    assert!(data.flags.is_empty() && data.summary.contains("Flags unknown"));
    let _ = state.update(Message::Refresh, None);
    let _ = state.update(
      Message::RefreshFailed(run(900, false, false).unwrap_err()),
      None,
    );
    assert!(matches!(&state.status, Status::Error(e) if e.contains("offline")));
    let data = state.loaded.as_ref().unwrap();
    assert!(data.summary.contains("Stale") && data.summary.contains("789"));
    assert!(data.flags.is_empty());
    assert!(data.summary.contains("Flags unavailable"));
    assert!(!data.summary.contains("Flags unknown"));
    assert!(state.results().any(|(_, item)| item.id == 42));
    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn rejects_game_before_fetch_or_cache_creation() {
    let home = std::env::temp_dir().join(format!("chillmelon-game-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    fs::create_dir(home.join("ChilloutVR_Data")).unwrap();
    fs::write(home.join("ChilloutVR.exe"), []).unwrap();
    let store = ConfigurationStore::from_home(&home);
    assert!(refresh(&store, |_| panic!("unsafe fetch")).is_err());
    assert_eq!(fs::read_dir(&home).unwrap().count(), 2);
    fs::remove_file(home.join("ChilloutVR.exe")).unwrap();
    store.setup().unwrap();
    fs::write(home.join(".chillmelon/config.yaml"), format!("version: 1\ninstallations:\n  - id: 11111111-1111-4111-8111-111111111111\n    name: Main\n    path: '{}'\n", home.display())).unwrap();
    assert!(refresh(&store, |_| panic!("registered game")).is_err());
    assert!(!home.join(".chillmelon/cache").exists());
    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn offline_cache_states_and_selection() {
    let home = std::env::temp_dir().join(format!("chillmelon-catalogue-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let store = ConfigurationStore::from_home(&home);
    let dir = store.catalogue_directory(None);
    let path = dir.join("catalogue.json");
    assert!(read(&store).unwrap_err().contains("missing"));
    assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
    store.setup().unwrap();
    fs::create_dir_all(&path).unwrap();
    assert!(read(&store).unwrap_err().contains("unavailable"));
    fs::remove_dir(&path).unwrap();
    fs::write(&path, "bad").unwrap();
    assert!(read(&store).unwrap_err().contains("invalid"));
    let write = |response: &str| {
      fs::write(
        &path,
        format!(r#"{{"last_successful_refresh_unix_seconds":123,"response":{response:?}}}"#),
      )
      .unwrap();
    };
    write("[]");
    let mut state = State::default();
    let _ = state.update(Message::Loaded(read(&store)), None);
    assert_eq!(state.status, Status::Empty);
    assert!(state.loaded.is_some());
    let fixture =
      include_str!("../../chillmelon-core/tests/fixtures/catalogue-optional-unknown.json")
        .replace("\"approvalStatus\": 2", "\"approvalStatus\": 99");
    write(&fixture);
    let _ = state.update(Message::Loaded(read(&store)), Some("ignored"));
    assert_eq!(state.status, Status::Ready);
    let data = state.loaded.as_ref().unwrap();
    let snapshot = &data.snapshot;
    assert!(data.summary.contains("123"));
    assert!(data.summary.contains("Stale"));
    assert!(data.summary.contains("Flags unknown"));
    assert!(matches_query(&snapshot.mods[0], "42"));
    assert!(matches_query(&snapshot.mods[0], "example"));
    assert!(details(&snapshot.mods[0]).contains("Unknown(99)"));
    assert!(details(&snapshot.mods[0]).contains("Retired"));
    let _ = state.update(Message::Select(0), None);
    assert_eq!(state.selected, Some(0));
    let _ = state.view(None);
    let _ = state.update(Message::Search("absent".into()), None);
    assert_eq!(state.selected, None);
    assert_eq!(state.results().count(), 0);
    assert_eq!(state.status, Status::Ready);
    let _ = state.view(None);
    let _ = state.update(Message::Loaded(Err("failure".into())), None);
    assert!(state.loaded.is_none());
    assert_eq!(state.status, Status::Error("failure".into()));
    fs::remove_dir_all(home).unwrap();
  }
}
