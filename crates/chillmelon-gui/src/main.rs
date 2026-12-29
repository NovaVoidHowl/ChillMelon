use chillmelon_gui::App;

fn main() -> iced::Result {
  iced::application(App::boot, App::update, App::view)
    .title("ChillMelon")
    .theme(App::theme)
    .subscription(|_| iced::system::theme_changes().map(chillmelon_gui::Message::SystemChanged))
    .run()
}
