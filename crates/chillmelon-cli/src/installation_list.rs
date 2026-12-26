use chillmelon_core::{ConfigurationError, ConfigurationStore, ConfigurationStoreError};
use serde_json::json;
use std::process::ExitCode;

use super::{failure, success, terminal_text};

pub fn run(json_mode: bool) -> ExitCode {
  let config = match ConfigurationStore::for_current_user().and_then(|store| store.load()) {
    Ok(config) => config,
    Err(error) => {
      let (status, code) = match &error {
        ConfigurationStoreError::Configuration(ConfigurationError::Missing { .. }) => {
          (2, "configuration_missing")
        }
        ConfigurationStoreError::Configuration(
          ConfigurationError::Yaml { .. }
          | ConfigurationError::UnsupportedVersion { .. }
          | ConfigurationError::Invalid { .. },
        ) => (2, "invalid_configuration"),
        _ => (1, "configuration_read_failed"),
      };
      return failure(json_mode, status, code, &error.to_string());
    }
  };

  let entries = config.installations();
  if json_mode {
    let installations: Vec<_> = entries
      .iter()
      .map(|entry| {
        json!({
          "id": entry.id().to_string(),
          "name": entry.name(),
          "path": entry.path(),
        })
      })
      .collect();
    return success(true, "", json!({"installations": installations}));
  }

  if entries.is_empty() {
    println!("No saved installations.");
  }
  for entry in entries {
    println!(
      "{}\t{}\t{}",
      entry.id(),
      terminal_text(entry.name()),
      terminal_text(&entry.path().to_string_lossy())
    );
  }
  ExitCode::SUCCESS
}
