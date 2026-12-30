#[cfg(test)]
#[path = "../../../tests/private.rs"]
pub mod private;

pub mod catalogue;
pub mod installations;
pub mod installed_mods;

use iced::widget::{button, column, radio, row, text};
use iced::{Element, Task};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
  #[default]
  Installations,
  InstalledMods,
  Catalogue,
}

pub use chillmelon_core::ThemeChoice;
use chillmelon_core::{ConfigurationError, ConfigurationStore, ConfigurationStoreError};
use iced::theme::Mode;

#[derive(Clone, Debug)]
pub enum Message {
  ChooseTheme(ThemeChoice),
  ThemeLoaded(Result<ThemeChoice, String>),
  ThemeSaved(Result<(), String>),
  InitialMode(Mode),
  SystemChanged(Mode),
  Navigate(Screen),
  Installations(installations::Message),
  InstalledMods(installed_mods::Message),
  Catalogue(catalogue::Message),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
  Loading,
  Ready,
  #[default]
  Empty,
  Error(String),
}

impl Status {
  fn label<'a>(&'a self, placeholder: &'a str) -> &'a str {
    match self {
      Self::Loading => "Loading…",
      Self::Ready => "Ready",
      Self::Empty => placeholder,
      Self::Error(reason) => reason,
    }
  }
}

#[derive(Default)]
pub struct App {
  theme_choice: ThemeChoice,
  system_mode: Option<Mode>,
  theme_chosen: bool,
  saving: Option<ThemeChoice>,
  theme_error: Option<String>,
  pub screen: Screen,
  pub installations: installations::State,
  pub installed_mods: installed_mods::State,
  pub catalogue: catalogue::State,
}

impl App {
  pub fn boot() -> (Self, Task<Message>) {
    let load = Task::perform(
      async {
        match ConfigurationStore::for_current_user().and_then(|store| store.snapshot()) {
          Ok(config) => Ok(config.theme()),
          Err(ConfigurationStoreError::Configuration(ConfigurationError::Missing { .. })) => {
            Ok(ThemeChoice::System)
          }
          Err(error) => Err(format!("Cannot load theme: {error}")),
        }
      },
      Message::ThemeLoaded,
    );
    let mut app = Self::default();
    app.installations.status = Status::Loading;
    (
      app,
      Task::batch([
        load,
        installations::restore().map(Message::Installations),
        iced::system::theme().map(Message::InitialMode),
      ]),
    )
  }

  fn save_theme(&mut self) -> Task<Message> {
    let choice = self.theme_choice;
    self.saving = Some(choice);
    Task::perform(
      async move {
        ConfigurationStore::for_current_user()
          .and_then(|store| store.set_theme(choice))
          .map_err(|error| format!("Cannot save theme: {error}"))
      },
      Message::ThemeSaved,
    )
  }

  pub fn theme(&self) -> Option<iced::Theme> {
    match self.theme_choice {
      ThemeChoice::System => Some(match self.system_mode {
        Some(Mode::Light) => iced::Theme::Light,
        _ => iced::Theme::Dark,
      }),
      ThemeChoice::Light => Some(iced::Theme::Light),
      ThemeChoice::Dark => Some(iced::Theme::Dark),
    }
  }

  pub fn update(&mut self, message: Message) -> Task<Message> {
    let selected = self.installations.selected_installation_id();
    match message {
      Message::ChooseTheme(choice) => {
        self.theme_choice = choice;
        self.theme_chosen = true;
        self.theme_error = None;
        if self.saving.is_none() {
          return self.save_theme();
        }
        Task::none()
      }
      Message::ThemeSaved(result) => {
        // Keep one write in flight and coalesce clicks to the latest choice.
        if self.saving.take() != Some(self.theme_choice) {
          return self.save_theme();
        }
        self.theme_error = result.err();
        Task::none()
      }
      Message::ThemeLoaded(result) => {
        if !self.theme_chosen {
          match result {
            Ok(choice) => self.theme_choice = choice,
            Err(error) => self.theme_error = Some(error),
          }
        }
        Task::none()
      }
      Message::InitialMode(mode) => {
        self.system_mode.get_or_insert(mode);
        Task::none()
      }
      Message::SystemChanged(mode) => {
        self.system_mode = Some(mode);
        Task::none()
      }
      Message::Navigate(screen) => {
        self.screen = screen;
        Task::none()
      }
      Message::Installations(message) => {
        let previous_id = selected.map(str::to_owned);
        let previous_path = self
          .installations
          .selected_installation_path()
          .map(ToOwned::to_owned);
        let task = self.installations.update(message);
        let id = self.installations.selected_installation_id();
        let path = self.installations.selected_installation_path();
        if (id, path) != (previous_id.as_deref(), previous_path.as_deref()) {
          let _ = self.installed_mods.update_with_path(
            installed_mods::Message::Status(Status::Empty),
            id,
            path,
          );
        }
        task.map(Message::Installations)
      }
      Message::InstalledMods(message) => self
        .installed_mods
        .update_with_path(
          message,
          selected,
          self.installations.selected_installation_path(),
        )
        .map(Message::InstalledMods),
      Message::Catalogue(message) => self
        .catalogue
        .update(message, selected)
        .map(Message::Catalogue),
    }
  }

  pub fn view(&self) -> Element<'_, Message> {
    let choice = |label, value| radio(label, value, Some(self.theme_choice), Message::ChooseTheme);
    let themes = row![
      text("Theme"),
      choice("System", ThemeChoice::System),
      choice("Light", ThemeChoice::Light),
      choice("Dark", ThemeChoice::Dark),
    ]
    .align_y(iced::Alignment::Center)
    .spacing(12)
    .wrap();

    let navigation = row![
      button("Installations").on_press(Message::Navigate(Screen::Installations)),
      button("Installed Mods").on_press(Message::Navigate(Screen::InstalledMods)),
      button("Catalogue").on_press(Message::Navigate(Screen::Catalogue)),
    ]
    .spacing(8);

    let selected = self.installations.selected_installation_id();
    let content = match self.screen {
      Screen::Installations => self.installations.view().map(Message::Installations),
      Screen::InstalledMods => self
        .installed_mods
        .view_with_path(selected, self.installations.selected_installation_path())
        .map(Message::InstalledMods),
      Screen::Catalogue => self.catalogue.view(selected).map(Message::Catalogue),
    };
    column![navigation, themes]
      .push(self.theme_error.as_deref().map(text))
      .push(content)
      .spacing(16)
      .padding(20)
      .into()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn system_theme_is_the_default_and_can_be_restored() {
    let mut app = App::default();
    assert_eq!(app.theme(), Some(iced::Theme::Dark));
    let _ = app.update(Message::SystemChanged(iced::theme::Mode::Light));
    assert_eq!(app.theme(), Some(iced::Theme::Light));
    let _ = app.update(Message::ChooseTheme(ThemeChoice::Dark));
    assert_eq!(app.theme(), Some(iced::Theme::Dark));
    let _ = app.update(Message::ThemeLoaded(Ok(ThemeChoice::Light)));
    let _ = app.update(Message::SystemChanged(iced::theme::Mode::Dark));
    let _ = app.update(Message::SystemChanged(iced::theme::Mode::Light));
    let _ = app.update(Message::InitialMode(iced::theme::Mode::Dark));
    let _ = app.update(Message::Navigate(Screen::Catalogue));
    assert_eq!(app.theme(), Some(iced::Theme::Dark));
    let _ = app.update(Message::ChooseTheme(ThemeChoice::Light));
    assert_eq!(app.theme(), Some(iced::Theme::Light));
    let _ = app.update(Message::ChooseTheme(ThemeChoice::System));
    assert_eq!(app.theme(), Some(iced::Theme::Light));
    let _ = app.update(Message::SystemChanged(iced::theme::Mode::None));
    assert_eq!(app.theme(), Some(iced::Theme::Dark));
  }

  #[test]
  fn startup_and_pending_writes_respect_the_latest_choice() {
    let mut app = App::default();
    let _ = app.update(Message::InitialMode(Mode::Light));
    assert_eq!(app.theme(), Some(iced::Theme::Light));
    let _ = app.update(Message::ThemeLoaded(Ok(ThemeChoice::Dark)));
    assert_eq!(app.theme(), Some(iced::Theme::Dark));
    for choice in [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System] {
      let _ = app.update(Message::ChooseTheme(choice));
    }
    assert_eq!(app.saving, Some(ThemeChoice::Light));
    let _ = app.update(Message::ThemeSaved(Err("old".into())));
    assert_eq!(app.saving, Some(ThemeChoice::System));
    assert_eq!(app.theme_error, None);
    let _ = app.update(Message::ThemeSaved(Err("failed".into())));
    assert_eq!(app.saving, None);
    assert_eq!(app.theme_error.as_deref(), Some("failed"));
    assert_eq!(app.theme(), Some(iced::Theme::Light));
  }

  #[test]
  fn returning_to_a_selection_rejects_its_previous_scan() {
    use installed_mods::Message::{Finished, Scan};
    let mut app = App::default();
    let select = |id: &str| Message::Installations(installations::Message::checked_for_test(id));
    let _ = app.update(select("A"));
    assert_eq!(app.installations.selected_installation_id(), Some("A"));
    let _ = app.update(Message::InstalledMods(Scan));
    assert_eq!(app.installed_mods.status, Status::Loading);
    let _ = app.update(select("B"));
    assert_eq!(app.installations.selected_installation_id(), Some("B"));
    assert_eq!(app.installed_mods.status, Status::Empty);
    let _ = app.update(select("A"));
    assert_eq!(app.installations.selected_installation_id(), Some("A"));
    let _ = app.update(Message::InstalledMods(Scan));
    let _ = app.update(Message::InstalledMods(Finished(2, Ok("old".into()))));
    assert_eq!(app.installed_mods.status, Status::Loading);
    let _ = app.update(Message::InstalledMods(Finished(5, Ok("new".into()))));
    assert_eq!(app.installed_mods.status, Status::Ready);
    let _ = app.update(Message::Installations(installations::Message::Edit(
      "draft".into(),
    )));
    assert_eq!(app.installed_mods.status, Status::Ready);
    let _ = app.update(Message::Installations(installations::Message::Clear));
    assert_eq!(app.installed_mods.status, Status::Empty);
  }

  #[test]
  fn navigation_preserves_independent_screen_status() {
    let mut app = App::default();
    assert_eq!(app.screen, Screen::Installations);
    assert_eq!(app.installations.status, Status::Empty);
    let _ = app.update(Message::Installations(installations::Message::Status(
      Status::Loading,
    )));
    let _ = app.update(Message::InstalledMods(installed_mods::Message::Status(
      Status::Ready,
    )));
    let _ = app.update(Message::Catalogue(catalogue::Message::Status(
      Status::Error("offline".into()),
    )));
    for screen in [
      Screen::InstalledMods,
      Screen::Catalogue,
      Screen::Installations,
    ] {
      let _ = app.update(Message::Navigate(screen));
      assert_eq!(app.screen, screen);
      let _ = app.view();
    }
    assert_eq!(app.installations.status, Status::Loading);
    assert_eq!(app.installed_mods.status, Status::Ready);
    assert_eq!(app.catalogue.status, Status::Error("offline".into()));
  }

  #[test]
  fn only_an_explicit_selection_supplies_a_target() {
    let mut app = App::default();
    for screen in [Screen::InstalledMods, Screen::Catalogue] {
      let _ = app.update(Message::Navigate(screen));
      assert_eq!(app.installations.selected_installation_id(), None);
      let _ = app.view();
    }
    let _ = app.update(Message::Installations(installations::Message::Refresh));
    let _ = app.update(Message::Navigate(Screen::InstalledMods));
    assert_eq!(app.installations.selected_installation_id(), None);
    assert_eq!(app.installations.selected_installation_path(), None);
    let _ = app.update(Message::Installations(installations::Message::Clear));
    assert_eq!(app.installations.status, Status::Empty);
    let _ = app.update(Message::Navigate(Screen::Catalogue));
    assert_eq!(app.installations.selected_installation_id(), None);
  }

  #[test]
  fn status_labels_use_the_placeholder_only_when_empty() {
    assert_eq!(Status::Empty.label("placeholder"), "placeholder");
    assert_eq!(Status::Loading.label("placeholder"), "Loading…");
    assert_eq!(Status::Ready.label("placeholder"), "Ready");
    assert_eq!(
      Status::Error("offline".into()).label("placeholder"),
      "offline"
    );
  }
}
