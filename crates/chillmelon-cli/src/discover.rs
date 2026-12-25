use chillmelon_core::discover_steam_installations;
use serde_json::json;
use std::process::ExitCode;

pub(super) fn run(json_mode: bool) -> ExitCode {
  let scan = match discover_steam_installations() {
    Ok(scan) => scan,
    Err(error) => {
      return super::failure(
        json_mode,
        1,
        "steam_discovery_failed",
        &format!("Cannot locate Steam: {error}"),
      );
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
  if installations.is_empty() {
    println!("No ChilloutVR installations found.");
  }
  for path in installations {
    println!("Installation: {path}");
  }
  for issue in issues {
    println!("Scan issue: {issue}");
  }
  ExitCode::SUCCESS
}
