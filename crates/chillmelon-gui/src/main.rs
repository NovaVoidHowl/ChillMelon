use chillmelon_gui::App;

fn main() -> iced::Result {
  iced::application(App::default, App::update, App::view)
    .title("ChillMelon")
    .theme(App::theme)
    .run()
}
