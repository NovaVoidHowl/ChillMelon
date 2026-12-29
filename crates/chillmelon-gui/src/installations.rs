use crate::Status;
use chillmelon_core::{
  Configuration, ConfigurationStore, ConfigurationStoreError, Installation, SteamDiscovery,
  discover_steam_installations, validate_game_directory,
};
use iced::widget::{button, column, row, scrollable, text, text_input};
use iced::{Element, Task};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Choice {
  id: Option<String>,
  name: String,
  path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct CheckedChoice(Choice);

impl Choice {
  fn saved(item: &Installation) -> Self {
    Self {
      id: Some(item.id().to_string()),
      name: item.name().into(),
      path: item.path().into(),
    }
  }

  fn unsaved(path: PathBuf) -> Self {
    Self {
      id: None,
      name: "Unsaved".into(),
      path,
    }
  }

  fn check(self) -> Result<CheckedChoice, String> {
    validate_game_directory(&self.path)
      .map_err(|e| format!("{} ({}): {e}", self.name, self.path.display()))?;
    Ok(CheckedChoice(self))
  }
}

#[derive(Clone, Debug, Default)]
pub struct Results {
  choices: Vec<Choice>,
  issues: Vec<String>,
  invalid_unsaved: bool,
}

impl Results {
  fn recheck(mut self, unsaved: Option<PathBuf>) -> Self {
    if let Some(path) = unsaved
      && let Err(error) = Choice::unsaved(path).check()
    {
      self.invalid_unsaved = true;
      self.issues.push(error);
    }
    self
  }
}

fn scan(
  settings: Result<Configuration, ConfigurationStoreError>,
  steam: Result<SteamDiscovery, String>,
) -> Results {
  let mut results = Results::default();
  let mut seen = std::collections::HashSet::new();
  let mut add = |choice: Choice| {
    let key = choice
      .path
      .canonicalize()
      .unwrap_or_else(|_| choice.path.clone());
    if seen.insert(key) {
      results.choices.push(choice);
    }
  };
  match settings {
    Ok(config) => {
      for item in config.installations() {
        match Choice::saved(item).check() {
          Ok(CheckedChoice(valid)) => add(valid),
          Err(error) => results.issues.push(error),
        }
      }
    }
    Err(error) => results.issues.push(format!("Settings: {error}")),
  }
  match steam {
    Ok(report) => {
      for path in report.installations {
        add(Choice::unsaved(path));
      }
      results
        .issues
        .extend(report.issues.iter().map(ToString::to_string));
    }
    Err(error) => results
      .issues
      .push(format!("Steam discovery failed: {error}")),
  }
  results
}

#[derive(Default)]
pub struct State {
  pub status: Status,
  selected_installation_id: Option<String>,
  selected_path: Option<PathBuf>,
  manual: String,
  results: Results,
  scanned: bool,
  generation: u64,
}

#[derive(Clone, Debug)]
pub enum Message {
  Status(Status),
  Clear,
  Refresh,
  Scanned(u64, Results),
  Edit(String),
  Check(Choice),
  Checked(u64, Result<CheckedChoice, String>),
}

impl Message {
  #[cfg(test)]
  pub(super) fn checked_for_test(id: &str) -> Self {
    let choice = Choice {
      id: Some(id.into()),
      name: id.into(),
      path: id.into(),
    };
    Self::Checked(0, Ok(CheckedChoice(choice)))
  }

  /// Build a selection from the installation the user clicked.
  pub fn select(installation: &Installation) -> Self {
    Self::Check(Choice::saved(installation))
  }
}

impl State {
  pub fn selected_installation_id(&self) -> Option<&str> {
    self.selected_installation_id.as_deref()
  }

  pub fn selected_installation_path(&self) -> Option<&Path> {
    self.selected_path.as_deref()
  }

  pub fn update(&mut self, message: Message) -> Task<Message> {
    match message {
      Message::Status(status) => self.status = status,
      Message::Clear => {
        self.generation += 1;
        self.status = if self.results.choices.is_empty() {
          Status::Empty
        } else {
          Status::Ready
        };
        self.selected_installation_id = None;
        self.selected_path = None;
      }
      Message::Edit(value) => self.manual = value,
      Message::Refresh => {
        self.status = Status::Loading;
        self.generation += 1;
        let generation = self.generation;
        let unsaved = self
          .selected_path
          .clone()
          .filter(|_| self.selected_installation_id.is_none());
        return Task::perform(
          async move {
            let settings =
              ConfigurationStore::for_current_user().and_then(|store| store.snapshot());
            scan(
              settings,
              discover_steam_installations().map_err(|e| e.to_string()),
            )
            .recheck(unsaved)
          },
          move |results| Message::Scanned(generation, results),
        );
      }
      Message::Scanned(generation, _) | Message::Checked(generation, _)
        if generation != self.generation =>
      {
        return Task::none();
      }
      Message::Scanned(_, results) => {
        self.scanned = true;
        self.status = if !results.choices.is_empty() || self.selected_path.is_some() {
          Status::Ready
        } else if results.issues.is_empty() {
          Status::Empty
        } else {
          Status::Error("No usable installations found. Check the issues below.".into())
        };
        if results.invalid_unsaved {
          self.selected_path = None;
          self.status =
            Status::Error("Unsaved selection unavailable. Choose a folder again.".into());
        } else if self.selected_installation_id.is_some()
          && !results.choices.iter().any(|choice| {
            choice.id == self.selected_installation_id
              && Some(&choice.path) == self.selected_path.as_ref()
          })
        {
          self.selected_installation_id = None;
          self.selected_path = None;
          self.status = Status::Error("Saved selection unavailable. Choose a folder again.".into());
        }
        self.results = results;
      }
      Message::Check(choice) => {
        self.selected_installation_id = None;
        self.selected_path = None;
        self.status = Status::Loading;
        self.generation += 1;
        let generation = self.generation;
        return Task::perform(async move { choice.check() }, move |result| {
          Message::Checked(generation, result)
        });
      }
      Message::Checked(_, Ok(CheckedChoice(choice))) => {
        self.selected_installation_id = choice.id;
        self.selected_path = Some(choice.path);
        self.status = Status::Ready;
      }
      Message::Checked(_, Err(error)) => {
        self.selected_installation_id = None;
        self.selected_path = None;
        self.status = Status::Error(error);
      }
    }
    Task::none()
  }

  pub fn view(&self) -> Element<'_, Message> {
    let idle = self.status != Status::Loading;
    let empty = if self.scanned {
      "No installations found."
    } else {
      "Scan or enter a game folder."
    };
    let mut content = column![
      text("Installations").size(28),
      text(self.status.label(empty)),
    ]
    .spacing(12);
    if let Some(path) = &self.selected_path {
      content = content
        .push(text(format!("Selected: {}", path.display())))
        .push(button("Clear selection").on_press_maybe(idle.then_some(Message::Clear)));
    }
    content = content
      .push(
        row![
          text_input("ChilloutVR folder", &self.manual).on_input(Message::Edit),
          button("Check and use").on_press_maybe(
            (idle && !self.manual.trim().is_empty())
              .then(|| Message::Check(Choice::unsaved(self.manual.clone().into())))
          ),
        ]
        .spacing(8),
      )
      .push(
        button("Scan saved folders and Steam").on_press_maybe(idle.then_some(Message::Refresh)),
      );
    for choice in &self.results.choices {
      let label = if choice.id.is_some() {
        &choice.name
      } else {
        "Steam (unsaved)"
      };
      content = content.push(
        row![
          button("Use").on_press_maybe(idle.then(|| Message::Check(choice.clone()))),
          text(format!("{label} — {}", choice.path.display())),
        ]
        .spacing(8),
      );
    }
    for issue in &self.results.issues {
      content = content.push(text(issue));
    }
    scrollable(content).into()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;

  #[test]
  fn scan_and_switch_without_saving_or_trusting_old_results() {
    let nonce = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let home = std::env::temp_dir().join(format!("chillmelon-gui-{}-{nonce}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let store = ConfigurationStore::from_home(&home);
    let settings = home.join(".chillmelon");
    let missing = scan(store.snapshot(), Err("offline".into()));
    assert!(missing.issues[0].contains("Settings"));
    assert!(missing.issues[1].contains("offline"));
    assert!(!settings.exists());

    let game = home.join("Game");
    let other = home.join("Other");
    for path in [&game, &other] {
      fs::create_dir(path).unwrap();
      fs::create_dir(path.join("ChilloutVR_Data")).unwrap();
      fs::write(path.join("ChilloutVR.exe"), []).unwrap();
    }
    fs::create_dir(&settings).unwrap();
    let id = "11111111-1111-4111-8111-111111111111";
    let yaml = format!(
      "version: 1\nselected_installation: {id}\ninstallations:\n  - id: {id}\n    name: Main\n    path: '{}'\n  - id: 22222222-2222-4222-8222-222222222222\n    name: Broken\n    path: '{}'\n",
      game.display(),
      home.join("missing").display()
    );
    let file = settings.join("config.yaml");
    fs::write(&file, &yaml).unwrap();
    let partial = scan(store.snapshot(), Err("offline".into()));
    assert_eq!(partial.choices.len(), 1);
    assert!(partial.issues.iter().any(|s| s.contains("offline")));
    let mut steam = chillmelon_core::discover_steam_installations_from(&[home.join("bad-steam")]);
    steam.installations = vec![game.clone(), other.clone()];
    let result = scan(store.snapshot(), Ok(steam));
    assert_eq!(result.choices.len(), 2);
    assert!(result.issues.iter().any(|s| s.contains("Broken")));
    assert!(result.issues.iter().any(|s| s.contains("bad-steam")));
    let mut state = State::default();
    assert_eq!(state.update(Message::Refresh).units(), 1);
    assert_eq!(state.status, Status::Loading);
    let _ = state.update(Message::Scanned(state.generation, result));
    assert_eq!(state.status, Status::Ready);
    let _ = state.view();
    assert_eq!(state.selected_installation_path(), None);
    assert_eq!(state.selected_installation_id(), None);
    let config = store.snapshot().unwrap();
    let Message::Check(saved) = Message::select(&config.installations()[0]) else {
      panic!("selection must request validation");
    };
    assert_eq!(state.update(Message::Check(saved.clone())).units(), 1);
    assert_eq!(state.status, Status::Loading);
    let _ = state.update(Message::Checked(state.generation, saved.clone().check()));
    assert_eq!(state.selected_installation_id(), Some(id));
    assert_eq!(state.selected_installation_path(), Some(game.as_path()));
    let mut app = crate::App {
      installations: state,
      ..Default::default()
    };
    let _ = app.update(crate::Message::Navigate(crate::Screen::InstalledMods));
    assert_eq!(app.installations.selected_installation_id(), Some(id));
    let _ = app.update(crate::Message::Installations(Message::Clear));
    let mut state = app.installations;
    assert_eq!(state.results.choices.len(), 2);
    assert_eq!(state.status, Status::Ready);
    assert_eq!(state.selected_installation_id(), None);
    assert_eq!(state.selected_installation_path(), None);
    let manual = Choice::unsaved(other.clone());
    let _ = state.update(Message::Check(manual.clone()));
    assert_eq!(state.selected_installation_id(), None);
    assert_eq!(state.selected_installation_path(), None);
    let _ = state.update(Message::Checked(state.generation, manual.check()));
    assert_eq!(state.selected_installation_id(), None);
    assert_eq!(state.selected_installation_path(), Some(other.as_path()));
    for valid in [true, false] {
      if !valid {
        fs::remove_file(other.join("ChilloutVR.exe")).unwrap();
      }
      let _ = state.update(Message::Refresh);
      let results = Results::default().recheck(state.selected_path.clone());
      let _ = state.update(Message::Scanned(state.generation, results));
      assert_eq!(state.status == Status::Ready, valid);
      assert_eq!(
        state.selected_installation_path(),
        valid.then_some(other.as_path())
      );
      assert_eq!(
        state.results.issues.iter().any(|e| e.contains("Other")),
        !valid
      );
    }
    let _ = state.update(Message::Refresh);
    let stale_scan = state.generation;
    let _ = state.update(Message::Check(saved.clone()));
    let stale_check = state.generation;
    let _ = state.update(Message::Clear);
    let _ = state.update(Message::Checked(stale_check, saved.clone().check()));
    assert_eq!(state.status, Status::Empty);
    assert_eq!(state.selected_installation_id(), None);
    assert_eq!(state.selected_installation_path(), None);
    let _ = state.update(Message::Check(saved.clone()));
    let _ = state.update(Message::Checked(state.generation, saved.clone().check()));
    let _ = state.update(Message::Scanned(stale_scan, Results::default()));
    assert_eq!(state.selected_installation_id(), Some(id));
    let _ = state.update(Message::Refresh);
    fs::remove_file(game.join("ChilloutVR.exe")).unwrap();
    let _ = state.update(Message::Scanned(
      state.generation,
      scan(store.snapshot(), Ok(SteamDiscovery::default())),
    ));
    assert_eq!(state.selected_installation_id(), None);
    assert_eq!(state.selected_installation_path(), None);
    let _ = state.update(Message::select(&config.installations()[0]));
    assert_eq!(state.selected_installation_id(), None);
    let _ = state.update(Message::Checked(state.generation, saved.check()));
    assert!(matches!(state.status, Status::Error(_)));
    assert_eq!(state.selected_installation_path(), None);
    assert_eq!(fs::read_to_string(file).unwrap(), yaml);
    assert!(!settings.join("config.lock").exists());
    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn empty_scan_and_bad_manual_path_are_distinct() {
    let mut state = State::default();
    let _ = state.update(Message::Scanned(state.generation, Results::default()));
    assert_eq!(state.status, Status::Empty);
    let _ = state.update(Message::Checked(
      state.generation,
      Choice::unsaved(PathBuf::new()).check(),
    ));
    assert!(matches!(state.status, Status::Error(_)));
    assert_eq!(state.selected_installation_path(), None);
    let _ = state.view();
  }
}
