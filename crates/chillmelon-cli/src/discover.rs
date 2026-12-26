use chillmelon_core::discover_steam_installations;
use serde_json::json;
use std::process::ExitCode;

fn terminal_text(text: &str) -> String {
  let mut result = String::new();
  for ch in text.chars() {
    if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
      result.extend(ch.escape_debug());
    } else {
      result.push(ch);
    }
  }
  result
}

pub(super) fn run(json_mode: bool) -> ExitCode {
  let scan = match discover_steam_installations() {
    Ok(scan) => scan,
    Err(error) => {
      let message = format!("Cannot locate Steam: {error}");
      let message = if json_mode {
        message
      } else {
        terminal_text(&message)
      };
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
  if installations.is_empty() {
    println!("No ChilloutVR installations found.");
  }
  for path in installations {
    println!("Installation: {}", terminal_text(&path));
  }
  for issue in issues {
    println!("Scan issue: {}", terminal_text(&issue));
  }
  ExitCode::SUCCESS
}
