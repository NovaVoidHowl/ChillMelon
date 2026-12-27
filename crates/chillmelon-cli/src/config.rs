use super::{acknowledge, failure};
use chillmelon_core::{
  ConfigurationError, ConfigurationStore, ConfigurationStoreError as StoreError, GameDirectoryError,
};
use serde_json::json;
use std::{path::Path, process::ExitCode};

pub fn setup(json_mode: bool) -> ExitCode {
  match ConfigurationStore::for_current_user().and_then(|store| store.setup()) {
    Ok(()) => acknowledge(
      json_mode,
      "Created empty configuration.",
      json!({"created": true}),
    ),
    Err(error) => report(json_mode, error),
  }
}

pub fn add(json_mode: bool, name: &str, path: &Path) -> ExitCode {
  match ConfigurationStore::for_current_user().and_then(|store| store.add_installation(name, path))
  {
    Ok(id) => acknowledge(
      json_mode,
      &format!("Registered installation {id}."),
      json!({"id": id.to_string()}),
    ),
    Err(error) => report(json_mode, error),
  }
}

pub(super) fn report(json_mode: bool, error: StoreError) -> ExitCode {
  let (status, code) = match &error {
    StoreError::Configuration(ConfigurationError::Missing { .. }) => (2, "configuration_missing"),
    StoreError::Configuration(ConfigurationError::Io { source, .. })
      if source.kind() == std::io::ErrorKind::InvalidData =>
    {
      (2, "invalid_configuration")
    }
    StoreError::HomeUnavailable
    | StoreError::Lock { .. }
    | StoreError::Configuration(ConfigurationError::Io { .. }) => (1, "configuration_read_failed"),
    StoreError::Configuration(_) => (2, "invalid_configuration"),
    StoreError::Resolution { .. }
    | StoreError::InvalidInstallation {
      source: GameDirectoryError::Io { .. },
      ..
    } => (1, "inspection_failed"),
    StoreError::InvalidInstallation { .. } => (2, "invalid_directory"),
    StoreError::Conflict { .. } => (3, "configuration_conflict"),
    _ => (1, "configuration_write_failed"),
  };
  failure(json_mode, status, code, &error.to_string())
}
