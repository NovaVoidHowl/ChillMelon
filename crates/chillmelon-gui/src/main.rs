use chillmelon_gui::{App, Screen, Status};
use iced::Element;
use iced::widget::{button, column, row, text};

fn main() -> iced::Result {
  iced::application(App::default, App::navigate, view)
    .title("ChillMelon")
    .run()
}

fn view(app: &App) -> Element<'_, Screen> {
  let navigation = row![
    button("Installations").on_press(Screen::Installations),
    button("Installed Mods").on_press(Screen::InstalledMods),
    button("Catalogue").on_press(Screen::Catalogue),
  ]
  .spacing(8);

  let (heading, placeholder) = match app.screen {
    Screen::Installations => (
      "Installations",
      "Installation discovery is not available yet.",
    ),
    Screen::InstalledMods => ("Installed Mods", "Mod scanning is not available yet."),
    Screen::Catalogue => ("Catalogue", "Catalogue loading is not available yet."),
  };
  let message = match &app.status {
    Status::Loading => "Loading…",
    Status::Ready => "Ready",
    Status::Empty => placeholder,
    Status::Error(reason) => reason.as_str(),
  };

  column![navigation, text(heading).size(28), text(message)]
    .spacing(16)
    .padding(20)
    .into()
}
