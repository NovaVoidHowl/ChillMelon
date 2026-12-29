use crate::Status;
use chillmelon_core::{
  CatalogueCacheError, CatalogueMod, CatalogueSnapshot, ConfigurationError, ConfigurationStore,
  ConfigurationStoreError, read_catalogue_cache,
};
use iced::widget::{button, column, row, scrollable, text, text_input};
use iced::{Element, Length, Task};
use std::io::ErrorKind;
use std::time::UNIX_EPOCH;

#[derive(Default)]
pub struct State {
  pub status: Status,
  snapshot: Option<CatalogueSnapshot>,
  query: String,
  selected: Option<usize>,
}

#[derive(Clone, Debug)]
pub enum Message {
  Status(Status),
  Read,
  Loaded(Result<CatalogueSnapshot, String>),
  Search(String),
  Select(usize),
}

fn read(store: &ConfigurationStore) -> Result<CatalogueSnapshot, String> {
  let config = match store.snapshot() {
    Ok(config) => Some(config),
    Err(ConfigurationStoreError::Configuration(ConfigurationError::Missing { .. })) => None,
    Err(error) => return Err(format!("Catalogue settings unavailable: {error}")),
  };
  let path = store
    .catalogue_directory(config.as_ref())
    .join("catalogue.json");
  read_catalogue_cache(&path).map_err(|error| {
    let reason = match &error {
      CatalogueCacheError::Io { source, .. } if source.kind() == ErrorKind::NotFound => "missing",
      CatalogueCacheError::Io { .. } => "unavailable",
      _ => "invalid",
    };
    format!("Catalogue cache {reason}: {error}")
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

fn summary(snapshot: &CatalogueSnapshot) -> String {
  let seconds = snapshot
    .last_successful_refresh
    .duration_since(UNIX_EPOCH)
    .unwrap_or_default()
    .as_secs();
  format!("Stale cache · Last successful refresh: {seconds} (Unix seconds) · Flags unknown")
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

impl State {
  pub fn update(
    &mut self,
    message: Message,
    _selected_installation_id: Option<&str>,
  ) -> Task<Message> {
    match message {
      Message::Status(status) => self.status = status,
      Message::Read if self.status == Status::Loading => (),
      Message::Read => {
        self.status = Status::Loading;
        self.snapshot = None;
        self.selected = None;
        return Task::perform(
          async {
            let store = ConfigurationStore::for_current_user()
              .map_err(|error| format!("Catalogue settings unavailable: {error}"))?;
            read(&store)
          },
          Message::Loaded,
        );
      }
      Message::Loaded(result) => {
        self.selected = None;
        self.status = match &result {
          Ok(snapshot) if snapshot.mods.is_empty() => Status::Empty,
          Ok(_) => Status::Ready,
          Err(error) => Status::Error(error.clone()),
        };
        self.snapshot = result.ok();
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
      .snapshot
      .iter()
      .flat_map(|snapshot| &snapshot.mods)
      .enumerate()
      .filter(move |(_, item)| matches_query(item, &query))
  }

  pub fn view<'a>(&'a self, _selected_installation_id: Option<&'a str>) -> Element<'a, Message> {
    let load = button("Read local cache")
      .on_press_maybe((self.status != Status::Loading).then_some(Message::Read));
    let mut page = column![row![text("Catalogue").size(28), load].spacing(16)].spacing(12);
    if matches!(self.status, Status::Loading | Status::Error(_)) {
      return page.push(text(self.status.label(""))).into();
    }
    let Some(snapshot) = &self.snapshot else {
      return page.push(text("Read the cache to browse offline.")).into();
    };
    page = page.push(text(summary(snapshot)));
    if snapshot.mods.is_empty() {
      return page.push(text("The cached catalogue is empty.")).into();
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
      list = list.push(
        button(text(format!("{name} · {}", item.id)))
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
  fn offline_cache_states_and_selection() {
    let home = std::env::temp_dir().join(format!("chillmelon-catalogue-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let store = ConfigurationStore::from_home(&home);
    let dir = store.catalogue_directory(None);
    let path = dir.join("catalogue.json");
    assert!(read(&store).unwrap_err().contains("missing"));
    assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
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
    assert!(state.snapshot.is_some());
    let fixture =
      include_str!("../../chillmelon-core/tests/fixtures/catalogue-optional-unknown.json")
        .replace("\"approvalStatus\": 2", "\"approvalStatus\": 99");
    write(&fixture);
    let _ = state.update(Message::Loaded(read(&store)), Some("ignored"));
    assert_eq!(state.status, Status::Ready);
    let snapshot = state.snapshot.as_ref().unwrap();
    assert!(summary(snapshot).contains("123"));
    assert!(summary(snapshot).contains("Stale"));
    assert!(summary(snapshot).contains("Flags unknown"));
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
    assert!(state.snapshot.is_none());
    assert_eq!(state.status, Status::Error("failure".into()));
    fs::remove_dir_all(home).unwrap();
  }
}
