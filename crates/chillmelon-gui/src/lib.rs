#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
  #[default]
  Installations,
  InstalledMods,
  Catalogue,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum Status {
  Loading,
  Ready,
  #[default]
  Empty,
  Error(String),
}

#[derive(Default)]
pub struct App {
  pub screen: Screen,
  pub selected_installation_id: Option<String>,
  pub status: Status,
}

impl App {
  pub fn navigate(&mut self, screen: Screen) {
    if self.screen != screen {
      self.screen = screen;
      self.status = Status::Empty;
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn starts_on_empty_installations_without_selection() {
    let app = App::default();
    assert_eq!(app.screen, Screen::Installations);
    assert_eq!(app.selected_installation_id, None);
    assert_eq!(app.status, Status::Empty);
  }

  #[test]
  fn navigation_keeps_selection_and_clears_previous_screen_status() {
    let mut app = App {
      selected_installation_id: Some("test-id".into()),
      ..App::default()
    };
    for (screen, status) in [
      (Screen::InstalledMods, Status::Loading),
      (Screen::Catalogue, Status::Ready),
      (Screen::Installations, Status::Error("offline".into())),
    ] {
      app.status = status;
      app.navigate(screen);
      assert_eq!(app.screen, screen);
      assert_eq!(app.status, Status::Empty);
      assert_eq!(app.selected_installation_id.as_deref(), Some("test-id"));
    }
  }
}
