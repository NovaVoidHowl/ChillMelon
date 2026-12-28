use crate::Status;
use iced::widget::{column, text};
use iced::{Element, Task};

#[derive(Default)]
pub struct State {
  pub status: Status,
}

#[derive(Clone, Debug)]
pub enum Message {
  Status(Status),
}

impl State {
  pub fn update(
    &mut self,
    message: Message,
    _selected_installation_id: Option<&str>,
  ) -> Task<Message> {
    let Message::Status(status) = message;
    self.status = status;
    Task::none()
  }

  pub fn view<'a>(&'a self, selected_installation_id: Option<&'a str>) -> Element<'a, Message> {
    column![
      text("Installed Mods").size(28),
      text(selected_installation_id.unwrap_or("No installation selected.")),
      text(self.status.label("Mod scanning is not available yet.")),
    ]
    .spacing(16)
    .into()
  }
}
