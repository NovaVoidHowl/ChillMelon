mod mod_list;

use chillmelon_core::{GameDirectoryError, validate_game_directory};
use serde_json::{Value, json};
use std::env;
use std::process::ExitCode;

const HELP: &str = "Check a ChilloutVR directory without changing files.
Usage: chillmelon installation validate <path> [--json]
       chillmelon mod list <game-path> [--json]
List DLL metadata and scan issues offline. Catalogue identification unavailable.
  --json         Write one JSON result to stdout
  -h, --help     Show this help
  -V, --version  Show the version
Use -- before a path starting with a dash.";

fn success(json_mode: bool, message: &str, data: Value) -> ExitCode {
  if json_mode {
    println!("{}", json!({"schema_version": 1, "ok": true, "data": data}));
  } else {
    println!("{message}");
  }
  ExitCode::SUCCESS
}

fn failure(json_mode: bool, status: u8, code: &str, message: &str) -> ExitCode {
  if json_mode {
    println!(
      "{}",
      json!({
        "schema_version": 1, "ok": false,
        "error": {"code": code, "message": message}
      })
    );
  } else {
    eprintln!("{message}");
  }
  ExitCode::from(status)
}

fn main() -> ExitCode {
  let mut words = Vec::new();
  let mut json_mode = false;
  let mut duplicate_json = false;
  let mut literal = false;
  for arg in env::args_os().skip(1) {
    if !literal && arg == "--json" {
      duplicate_json |= json_mode;
      json_mode = true;
    } else {
      literal |= arg == "--";
      words.push(arg);
    }
  }
  let bad_input = || {
    failure(
      json_mode,
      2,
      "invalid_arguments",
      "Expected installation validate <path> or mod list <game-path>. See --help.",
    )
  };
  if duplicate_json {
    return bad_input();
  }
  if let Some((last, prefix)) = words.split_last() {
    if (last == "--help" || last == "-h")
      && (prefix.is_empty()
        || prefix == ["mod"]
        || prefix == ["mod", "list"]
        || prefix == ["installation"]
        || prefix == ["installation", "validate"])
    {
      return success(json_mode, HELP, json!({"help": HELP}));
    }
    if prefix.is_empty() && (last == "--version" || last == "-V") {
      let version = env!("CARGO_PKG_VERSION");
      return success(
        json_mode,
        &format!("chillmelon {version}"),
        json!({"version": version}),
      );
    }
  }
  let [group, action, rest @ ..] = words.as_slice() else {
    return bad_input();
  };
  let list_mods = group == "mod" && action == "list";
  if !list_mods && (group != "installation" || action != "validate") {
    return bad_input();
  }
  let path = match rest {
    [path] if !path.as_encoded_bytes().starts_with(b"-") => path,
    [separator, path] if separator == "--" => path,
    _ => return bad_input(),
  };
  if path.is_empty() {
    return bad_input();
  }
  match validate_game_directory(path) {
    Ok(()) if list_mods => mod_list::list(path.as_ref(), json_mode),
    Ok(()) => success(
      json_mode,
      "Valid ChilloutVR directory.",
      json!({"valid": true}),
    ),
    Err(err @ GameDirectoryError::Io { .. }) => {
      failure(json_mode, 1, "inspection_failed", &err.to_string())
    }
    Err(err) => failure(json_mode, 2, "invalid_directory", &err.to_string()),
  }
}
