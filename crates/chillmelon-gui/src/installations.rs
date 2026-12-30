use crate::Status;
use chillmelon_core::{
  Configuration, ConfigurationError, ConfigurationStore, ConfigurationStoreError, Installation,
  SteamDiscovery, discover_steam_installations, validate_game_directory,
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

  fn use_saved(self, store: &ConfigurationStore) -> Result<CheckedChoice, String> {
    let id = self
      .id
      .as_deref()
      .and_then(|id| id.parse().ok())
      .ok_or("Invalid installation ID")?;
    store
      .select_at_path(id, &self.path)
      .map_err(|e| format!("Cannot save selection: {e}"))?;
    Ok(CheckedChoice(self))
  }

  fn check(self) -> Result<CheckedChoice, String> {
    validate_game_directory(&self.path)
      .map_err(|e| format!("{} ({}): {e}", self.name, self.path.display()))?;
    Ok(CheckedChoice(self))
  }
}

#[derive(Clone, Debug, Default)]
struct SteamScan {
  paths: Vec<PathBuf>,
  issues: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Results {
  choices: Vec<Choice>,
  steam: SteamScan,
  issues: Vec<String>,
  invalid_unsaved: bool,
  missing: bool,
  unavailable: bool,
  remembered: Option<String>,
}

impl Results {
  fn reload(store: &ConfigurationStore, cached: SteamScan) -> Self {
    let mut steam = SteamDiscovery::default();
    let mut issues = cached.issues;
    for path in cached.paths {
      match Choice::unsaved(path).check() {
        Ok(CheckedChoice(valid)) => steam.installations.push(valid.path),
        Err(error) => issues.push(error),
      }
    }
    let mut results = scan(store.snapshot(), Ok(steam));
    results.steam.issues = issues;
    results
  }

  fn status(&self) -> Status {
    if !self.choices.is_empty() {
      Status::Ready
    } else if self.issues.is_empty() && self.steam.issues.is_empty() {
      Status::Empty
    } else {
      Status::Error("No usable installations found. Check the issues below.".into())
    }
  }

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
  let mut seen = std::collections::HashMap::new();
  let mut add = |choice: Choice, preferred: bool| {
    let key = choice
      .path
      .canonicalize()
      .unwrap_or_else(|_| choice.path.clone());
    if let Some(&index) = seen.get(&key) {
      if preferred {
        results.choices[index] = choice;
      }
    } else {
      seen.insert(key, results.choices.len());
      results.choices.push(choice);
    }
  };
  match settings {
    Ok(config) => {
      results.remembered = config.selected_installation().map(|id| id.to_string());
      for item in config.installations() {
        match Choice::saved(item).check() {
          Ok(CheckedChoice(valid)) => add(valid, Some(item.id()) == config.selected_installation()),
          Err(error) => results.issues.push(error),
        }
      }
    }
    Err(error) => {
      results.missing = matches!(
        error,
        ConfigurationStoreError::Configuration(ConfigurationError::Missing { .. })
      );
      results.unavailable = true;
      results.issues.push(format!("Settings: {error}"));
    }
  }
  match steam {
    Ok(report) => {
      results.steam.paths = report.installations;
      for path in &results.steam.paths {
        add(Choice::unsaved(path.clone()), false);
      }
      results
        .steam
        .issues
        .extend(report.issues.iter().map(ToString::to_string));
    }
    Err(error) => results
      .steam
      .issues
      .push(format!("Steam discovery failed: {error}")),
  }
  results
}

#[cfg(test)]
fn saved(store: &ConfigurationStore) -> Results {
  scan(store.snapshot(), Ok(SteamDiscovery::default()))
}

pub fn restore() -> Task<Message> {
  Task::perform(
    async {
      let settings = ConfigurationStore::for_current_user().and_then(|store| store.snapshot());
      scan(settings, Ok(SteamDiscovery::default()))
    },
    |results| Message::Restored(0, results),
  )
}

#[derive(Clone, Debug)]
pub enum Change {
  Setup,
  Register(String, PathBuf),
  Clear(String),
}

impl Change {
  fn apply(self, store: &ConfigurationStore) -> Result<(), ConfigurationStoreError> {
    match self {
      Self::Setup => store.setup(),
      Self::Register(name, path) => store.add_installation(&name, path).map(|_| ()),
      Self::Clear(id) => store.clear_selection(&id),
    }
  }
}

#[derive(Default)]
pub struct State {
  pub status: Status,
  selected_installation_id: Option<String>,
  selected_path: Option<PathBuf>,
  manual: String,
  name: String,
  results: Results,
  scanned: bool,
  generation: u64,
}

#[derive(Clone, Debug)]
pub enum Message {
  Status(Status),
  Name(String),
  Save(Change),
  Saved(u64, Result<Results, String>),
  Restored(u64, Results),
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
      Message::Name(name) => self.name = name,
      Message::Restored(generation, _) | Message::Saved(generation, _)
        if generation != self.generation =>
      {
        return Task::none();
      }
      Message::Restored(_, results) => {
        self.selected_installation_id = results.remembered.clone();
        return self.update(Message::Scanned(self.generation, results));
      }
      Message::Save(change) => {
        let steam = self.results.steam.clone();
        self.status = Status::Loading;
        self.generation += 1;
        let generation = self.generation;
        let unsaved = self
          .selected_path
          .clone()
          .filter(|_| self.selected_installation_id.is_none());
        return Task::perform(
          async move {
            ConfigurationStore::for_current_user()
              .and_then(|store| {
                change.apply(&store)?;
                Ok(Results::reload(&store, steam).recheck(unsaved))
              })
              .map_err(|error| format!("Cannot save settings: {error}"))
          },
          move |result| Message::Saved(generation, result),
        );
      }
      Message::Saved(_, Ok(results)) => {
        return self.update(Message::Scanned(self.generation, results));
      }
      Message::Saved(_, Err(error)) => self.status = Status::Error(error),
      Message::Clear => {
        let saved = if self.selected_path.take().is_some() {
          self.selected_installation_id.take()
        } else {
          self.results.remembered.clone()
        };
        self.generation += 1;
        self.status = self.results.status();
        if let Some(id) = saved {
          return self.update(Message::Save(Change::Clear(id)));
        }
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
        self.status = if self.selected_path.is_some() {
          Status::Ready
        } else {
          results.status()
        };
        if results.invalid_unsaved {
          self.selected_path = None;
          self.status =
            Status::Error("Unsaved selection unavailable. Choose a folder again.".into());
        } else if self.selected_installation_id.is_some() {
          // Only saved choices validated by this scan may replace the active one.
          let selected = results.remembered.as_ref().and_then(|id| {
            results.choices.iter().find(|choice| {
              choice.id.as_ref() == Some(id)
                && (choice.id != self.selected_installation_id
                  || self
                    .selected_path
                    .as_ref()
                    .is_none_or(|path| path == &choice.path))
            })
          });
          self.selected_installation_id = selected.and_then(|choice| choice.id.clone());
          self.selected_path = selected.map(|choice| choice.path.clone());
          if selected.is_none() {
            self.status =
              Status::Error("Saved selection unavailable. Choose a folder again.".into());
          }
        }
        self.results = results;
      }
      Message::Check(choice) => {
        self.selected_installation_id = None;
        self.selected_path = None;
        self.status = Status::Loading;
        self.generation += 1;
        let generation = self.generation;
        return Task::perform(
          async move {
            if choice.id.is_some() {
              let store = ConfigurationStore::for_current_user().map_err(|e| e.to_string())?;
              choice.use_saved(&store)
            } else {
              choice.check()
            }
          },
          move |result| Message::Checked(generation, result),
        );
      }
      Message::Checked(_, Ok(CheckedChoice(choice))) => {
        if choice.id.is_some() {
          self.results.remembered = choice.id.clone();
        }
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
      content = content.push(text(format!("Selected: {}", path.display())));
    }
    if let Some(id) = &self.results.remembered {
      content = content.push(text(format!("Saved installation ID: {id}")));
    }
    if self.selected_path.is_some() || self.results.remembered.is_some() {
      let label = if self.selected_path.is_none() {
        "Forget saved selection"
      } else {
        "Clear selection"
      };
      content = content.push(button(label).on_press_maybe(idle.then_some(Message::Clear)));
    }
    if self.results.missing {
      content = content.push(
        button("Set up settings").on_press_maybe(idle.then_some(Message::Save(Change::Setup))),
      );
    } else if self.scanned
      && !self.results.unavailable
      && self.selected_installation_id.is_none()
      && let Some(path) = &self.selected_path
    {
      content = content.push(
        row![
          text_input("Installation name", &self.name).on_input(Message::Name),
          button("Register folder").on_press_maybe(
            (idle && !self.name.trim().is_empty())
              .then(|| Message::Save(Change::Register(self.name.clone(), path.clone())))
          )
        ]
        .spacing(8),
      );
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
    for issue in self.results.issues.iter().chain(&self.results.steam.issues) {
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
    assert!(missing.steam.issues[0].contains("offline"));
    assert!(!settings.exists());

    let game = home.join("Game");
    let other = home.join("Other");
    for path in [&game, &other] {
      fs::create_dir(path).unwrap();
      fs::create_dir(path.join("ChilloutVR_Data")).unwrap();
      fs::write(path.join("ChilloutVR.exe"), []).unwrap();
    }
    store.setup().unwrap();
    fs::remove_file(settings.join("config.lock")).unwrap();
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
    assert!(partial.steam.issues.iter().any(|s| s.contains("offline")));
    let mut steam = chillmelon_core::discover_steam_installations_from(&[home.join("bad-steam")]);
    steam.installations = vec![game.clone(), other.clone()];
    let result = scan(store.snapshot(), Ok(steam));
    assert_eq!(result.choices.len(), 2);
    assert!(result.issues.iter().any(|s| s.contains("Broken")));
    assert!(result.steam.issues.iter().any(|s| s.contains("bad-steam")));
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
    assert_eq!(state.status, Status::Loading);
    let _ = state.update(Message::Saved(state.generation, Ok(state.results.clone())));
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
    assert!(matches!(state.status, Status::Error(_)));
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
  fn setup_keeps_steam_failure_until_a_clean_scan() {
    let home = std::env::temp_dir().join(format!("gui-offline-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let store = ConfigurationStore::from_home(&home);
    let failed = scan(store.snapshot(), Err("offline".into()));
    Change::Setup.apply(&store).unwrap();
    let results = Results::reload(&store, failed.steam);
    let mut state = State::default();
    let _ = state.update(Message::Saved(state.generation, Ok(results)));
    assert!(matches!(state.status, Status::Error(_)));
    assert!(state.results.issues.is_empty());
    assert_eq!(
      state.results.steam.issues,
      ["Steam discovery failed: offline"]
    );
    let _ = state.update(Message::Clear);
    assert!(matches!(state.status, Status::Error(_)));
    let _ = state.update(Message::Scanned(state.generation, saved(&store)));
    assert_eq!(state.status, Status::Empty);
    assert!(state.results.steam.issues.is_empty());
    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn saves_recheck_steam_choices() {
    let home = std::env::temp_dir().join(format!("gui-steam-{}", std::process::id()));
    let store = ConfigurationStore::from_home(&home);
    let game = home.join("Game");
    let other = home.join("Other");
    for path in [&game, &other] {
      fs::create_dir_all(path.join("ChilloutVR_Data")).unwrap();
      fs::write(path.join("ChilloutVR.exe"), []).unwrap();
    }
    let mut steam = chillmelon_core::discover_steam_installations_from(&[home.join("bad-steam")]);
    steam.installations.extend([game.clone(), other.clone()]);
    let mut results = scan(store.snapshot(), Ok(steam));
    for change in [Change::Setup, Change::Register("Main".into(), game.clone())] {
      change.apply(&store).unwrap();
      results = Results::reload(&store, results.steam);
      assert!(results.issues.is_empty());
      assert_eq!(results.steam.issues.len(), 1);
      assert!(results.steam.issues[0].contains("bad-steam"));
      assert_eq!(results.choices.len(), 2);
      assert_eq!(results.choices[1].path, other);
    }
    let choice = results.choices[0].clone();
    choice.clone().use_saved(&store).unwrap();
    Change::Clear(choice.id.unwrap()).apply(&store).unwrap();
    results = Results::reload(&store, results.steam);
    assert!(results.issues.is_empty());
    assert_eq!(results.steam.issues.len(), 1);
    assert!(results.steam.issues[0].contains("bad-steam"));
    assert_eq!(results.choices.len(), 2);
    assert_eq!(results.choices[1].path, other);
    assert!(results.choices[0].id.is_some());
    fs::remove_file(other.join("ChilloutVR.exe")).unwrap();
    for _ in 0..2 {
      let saved = results.choices[0].clone();
      saved.clone().use_saved(&store).unwrap();
      Change::Clear(saved.id.unwrap()).apply(&store).unwrap();
      results = Results::reload(&store, results.steam);
      assert_eq!(results.steam.issues.len(), 2);
      assert!(results.steam.issues[0].contains("bad-steam"));
      assert!(results.steam.issues[1].contains("Other"));
      assert!(results.issues.is_empty());
      assert_eq!(results.choices.len(), 1);
      assert!(results.choices[0].id.is_some());
      assert!(!results.steam.paths.contains(&other));
    }
    results = scan(store.snapshot(), Ok(SteamDiscovery::default()));
    assert!(results.steam.issues.is_empty());
    assert!(results.issues.is_empty());

    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn restore_prefers_remembered_alias() {
    let home = std::env::temp_dir().join(format!("gui-alias-{}", std::process::id()));
    let store = ConfigurationStore::from_home(&home);
    let game = home.join("Game");
    fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
    fs::write(game.join("ChilloutVR.exe"), []).unwrap();
    Change::Setup.apply(&store).unwrap();
    let id = "22222222-2222-4222-8222-222222222222";
    let alias = game.join("ChilloutVR_Data").join("..");
    fs::write(
      home.join(".chillmelon/config.yaml"),
      format!(
        "version: 1\nselected_installation: {id}\ninstallations:\n  - id: 11111111-1111-4111-8111-111111111111\n    name: Main\n    path: '{}'\n  - id: {id}\n    name: Alias\n    path: '{}'\n",
        game.display(), alias.display()
      ),
    ).unwrap();
    let mut state = State::default();
    let _ = state.update(Message::Restored(0, saved(&store)));
    assert_eq!(state.selected_installation_id(), Some(id));
    assert_eq!(state.results.choices.len(), 1);
    assert_eq!(state.selected_path, Some(alias));
    let main = "11111111-1111-4111-8111-111111111111";
    store.select_installation(main.parse().unwrap()).unwrap();
    let _ = state.update(Message::Scanned(0, saved(&store)));
    assert_eq!(state.selected_installation_id(), Some(main));
    assert_eq!(state.selected_path, Some(game));
    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn rescan_tracks_external_selection_and_removal() {
    let home = std::env::temp_dir().join(format!("gui-rescan-{}", std::process::id()));
    let store = ConfigurationStore::from_home(&home);
    fs::create_dir_all(&home).unwrap();
    store.setup().unwrap();
    let register = |name: &str| {
      let path = home.join(name);
      fs::create_dir_all(path.join("ChilloutVR_Data")).unwrap();
      fs::write(path.join("ChilloutVR.exe"), []).unwrap();
      store.add_installation(name, path).unwrap()
    };
    let first = register("First");
    let second = register("Second");
    store.select_installation(first).unwrap();
    let mut state = State::default();
    let _ = state.update(Message::Restored(0, saved(&store)));
    let stale_clear = Change::Clear(state.selected_installation_id.clone().unwrap());
    store.select_installation(second).unwrap();
    assert!(stale_clear.apply(&store).is_err());
    assert_eq!(
      store.snapshot().unwrap().selected_installation(),
      Some(second)
    );
    let _ = state.update(Message::Scanned(0, saved(&store)));
    assert_eq!(state.selected_installation_id, Some(second.to_string()));
    assert_eq!(
      state.selected_path,
      Some(home.join("Second").canonicalize().unwrap())
    );
    let mut manual = State::default();
    let path = home.join("First");
    let _ = manual.update(Message::Checked(0, Choice::unsaved(path.clone()).check()));
    let _ = manual.update(Message::Scanned(
      0,
      saved(&store).recheck(Some(path.clone())),
    ));
    assert_eq!(manual.selected_path, Some(path));
    assert_eq!(manual.selected_installation_id, None);
    assert_eq!(manual.update(Message::Clear).units(), 0);
    Change::Clear(second.to_string()).apply(&store).unwrap();
    let _ = state.update(Message::Scanned(0, saved(&store)));
    assert_eq!(state.selected_installation_id, None);
    assert_eq!(state.selected_path, None);
    assert_eq!(state.update(Message::Clear).units(), 0);
    fs::remove_dir_all(home).unwrap();
  }

  #[test]
  fn settings_survive_restart_and_reject_conflicts_and_bad_paths() {
    let home = std::env::temp_dir().join(format!(
      "gui-settings-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    let store = ConfigurationStore::from_home(&home);
    fs::create_dir(&home).unwrap();
    assert!(saved(&store).missing);
    Change::Setup.apply(&store).unwrap();
    let file = home.join(".chillmelon/config.yaml");
    let a = home.join("A");
    let b = home.join("B");
    for path in [&a, &b] {
      fs::create_dir_all(path.join("ChilloutVR_Data")).unwrap();
      fs::write(path.join("ChilloutVR.exe"), []).unwrap();
    }
    let register =
      |name: &str, path: &Path| Change::Register(name.into(), path.into()).apply(&store);
    register("Main", &a).unwrap();
    assert!(Change::Setup.apply(&store).is_err());
    assert!(register(" main ", &b).is_err());
    assert!(register("Duplicate", &a).is_err());
    assert!(register("Missing", &home.join("missing")).is_err());
    register("Other", &b).unwrap();
    assert!(saved(&store).remembered.is_none());
    for choice in saved(&store).choices {
      choice.clone().use_saved(&store).unwrap();
      let mut state = State::default();
      let _ = state.update(Message::Restored(0, saved(&store)));
      assert_eq!(state.selected_path, Some(choice.path));
    }
    let stale = saved(&store).choices[1].clone();
    let mut changed = stale.clone();
    changed.path = a.clone();
    assert!(changed.use_saved(&store).is_err());
    let lock = home.join(".chillmelon/config.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let mut state = State::default();
    let _ = state.update(Message::Checked(0, stale.clone().use_saved(&store)));
    assert!(matches!(state.status, Status::Error(_)));
    assert!(state.selected_path.is_none());
    fs::remove_dir(&lock).unwrap();
    assert_eq!(saved(&store).remembered, stale.id);

    fs::remove_file(b.join("ChilloutVR.exe")).unwrap();
    let mut state = State::default();
    let _ = state.update(Message::Restored(0, saved(&store)));
    assert!(state.selected_path.is_none());
    assert!(!state.results.issues.is_empty());
    assert!(matches!(state.status, Status::Error(_)));
    Change::Clear(stale.id.clone().unwrap())
      .apply(&store)
      .unwrap();
    assert!(store.snapshot().unwrap().selected_installation().is_none());
    fs::write(&file, "version: bad").unwrap();
    assert!(saved(&store).unavailable);
    assert!(Change::Setup.apply(&store).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "version: bad");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(saved(&store).unavailable);
    assert!(
      Change::Clear(stale.id.clone().unwrap())
        .apply(&store)
        .is_err()
    );
    assert!(stale.use_saved(&store).is_err());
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
