use crate::Status;
use chillmelon_core::Installation;
use iced::widget::{column, text};
use iced::{Element, Task};

#[derive(Default)]
pub struct State {
  pub status: Status,
  /// Only an explicit GUI choice sets this target.
  selected_installation_id: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Message {
  Status(Status),
  Select(Option<String>),
}

impl Message {
  /// Build a selection from the installation the user clicked.
  pub fn select(installation: &Installation) -> Self {
    Self::Select(Some(installation.id().to_string()))
  }
}

impl State {
  pub fn selected_installation_id(&self) -> Option<&str> {
    self.selected_installation_id.as_deref()
  }

  pub fn update(&mut self, message: Message) -> Task<Message> {
    match message {
      Message::Status(status) => self.status = status,
      Message::Select(id) => self.selected_installation_id = id,
    }
    Task::none()
  }

  pub fn view(&self) -> Element<'_, Message> {
    column![
      text("Installations").size(28),
      text(
        self
          .status
          .label("Installation discovery is not available yet.")
      ),
    ]
    .spacing(16)
    .into()
  }
}
