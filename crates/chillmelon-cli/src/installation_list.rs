use chillmelon_core::ConfigurationStore;
use serde_json::json;
use std::process::ExitCode;

use super::{config, success, terminal_text};

pub fn run(json_mode: bool) -> ExitCode {
  let config = match ConfigurationStore::for_current_user().and_then(|store| store.load()) {
    Ok(config) => config,
    Err(error) => return config::report(json_mode, error),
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

  super::stdout(|out| {
    if entries.is_empty() {
      writeln!(out, "No saved installations.")?;
    }
    for entry in entries {
      writeln!(
        out,
        "{}\t{}\t{}",
        entry.id(),
        terminal_text(entry.name()),
        terminal_text(&entry.path().to_string_lossy())
      )?;
    }
    Ok(())
  })
}
