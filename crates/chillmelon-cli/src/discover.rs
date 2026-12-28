use chillmelon_core::discover_steam_installations;
use serde_json::json;
use std::process::ExitCode;

use super::terminal_text;

pub(super) fn run(json_mode: bool) -> ExitCode {
  let scan = match discover_steam_installations() {
    Ok(scan) => scan,
    Err(error) => {
      let message = format!("Cannot locate Steam: {error}");
      return super::failure(json_mode, 1, "steam_discovery_failed", &message);
    }
  };
  let installations: Vec<_> = scan
    .installations
    .iter()
    .map(|path| path.to_string_lossy())
    .collect();
  let issues: Vec<_> = scan.issues.iter().map(ToString::to_string).collect();
  if json_mode {
    return super::success(
      true,
      "",
      json!({"installations": installations, "issues": issues}),
    );
  }
  super::stdout(|out| {
    if installations.is_empty() {
      writeln!(out, "No ChilloutVR installations found.")?;
    }
    for path in installations {
      writeln!(out, "Installation: {}", terminal_text(&path))?;
    }
    for issue in issues {
      writeln!(out, "Scan issue: {}", terminal_text(&issue))?;
    }
    Ok(())
  })
}
