mod catalogue;
mod config;
mod discover;
mod installation_list;
mod mod_list;
mod mod_state;

use chillmelon_core::{GameDirectoryError, validate_game_directory};
use serde_json::{Value, json};
use std::env;
use std::io::{self, Write};
use std::process::ExitCode;

const HELP: &str = "Check ChilloutVR installations and browse mods.
Only setup and add write settings. No command edits game files.

Usage:
  chillmelon config setup [--json]
  chillmelon installation discover [--json]
  chillmelon installation validate <path> [--json]
  chillmelon installation add <name> <game-path> [--json]
  chillmelon installation list [--json]
  chillmelon mod list <game-path> [--json]
  chillmelon mod list --installation <name> [--json]
  chillmelon mod state <game-path> <cache-directory> [--json]
  chillmelon catalogue refresh <cache-directory> [--json]
  chillmelon catalogue list <cache-directory> [--json]
  chillmelon catalogue search <cache-directory> <query> [--json]
  chillmelon catalogue details <cache-directory> <selector> [--json]

Commands:
  config setup           Create empty settings without replacing existing settings
  installation discover  Scan Steam libraries and show scan issues
  installation validate  Check a ChilloutVR directory
  installation add       Save a validated directory and print its ID
  installation list      Show saved IDs, names and paths without checking paths
  mod list               List DLL metadata and scan issues offline by path or saved name
  mod state              Identify DLLs offline using stale cached data
  catalogue refresh      Fetch mods and flags over HTTPS and replace catalogue.json
  catalogue list         Browse cached mods offline
  catalogue search       Find cached names and aliases by substring or exact ID
  catalogue details      Show one cached entry by exact ID, name or alias

Options:
  --json                 Write one JSON result to stdout
  -h, --help             Show this help
  -V, --version          Show the version

Use -- before positional values starting with a dash, e.g. mod list --installation -- -Main.
Loading existing configuration may create config.lock.
Mod listing does not identify catalogue entries.";

enum Pipe {
  Quiet,
  Required,
}

fn output(
  mut writer: impl Write,
  status: ExitCode,
  pipe: Pipe,
  render: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> ExitCode {
  match render(&mut writer).and_then(|()| writer.flush()) {
    Ok(()) => status,
    Err(_) if status != ExitCode::SUCCESS => status,
    Err(error) if matches!(pipe, Pipe::Quiet) && error.kind() == io::ErrorKind::BrokenPipe => {
      status
    }
    Err(_) => ExitCode::FAILURE,
  }
}

fn stdout(render: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> ExitCode {
  output(io::stdout().lock(), ExitCode::SUCCESS, Pipe::Quiet, render)
}

fn success(json_mode: bool, message: &str, data: Value) -> ExitCode {
  stdout(|out| render_success(out, json_mode, message, data))
}

fn acknowledge(json_mode: bool, message: &str, data: Value) -> ExitCode {
  output(
    io::stdout().lock(),
    ExitCode::SUCCESS,
    Pipe::Required,
    |out| render_success(out, json_mode, message, data),
  )
}

fn render_success(
  out: &mut dyn Write,
  json_mode: bool,
  message: &str,
  data: Value,
) -> io::Result<()> {
  if json_mode {
    writeln!(
      out,
      "{}",
      json!({"schema_version": 1, "ok": true, "data": data})
    )
  } else {
    writeln!(out, "{message}")
  }
}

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

fn failure(json_mode: bool, status: u8, code: &str, message: &str) -> ExitCode {
  if json_mode {
    output(
      io::stdout().lock(),
      ExitCode::from(status),
      Pipe::Quiet,
      |out| {
        writeln!(
          out,
          "{}",
          json!({
            "schema_version": 1, "ok": false,
            "error": {"code": code, "message": message}
          })
        )
      },
    )
  } else {
    output(
      io::stderr().lock(),
      ExitCode::from(status),
      Pipe::Quiet,
      |out| writeln!(out, "{}", terminal_text(message)),
    )
  }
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
      "Invalid arguments. See --help.",
    )
  };
  if duplicate_json {
    return bad_input();
  }
  if let Some((last, prefix)) = words.split_last() {
    if (last == "--help" || last == "-h")
      && (prefix.is_empty()
        || prefix == ["config"]
        || prefix == ["config", "setup"]
        || prefix == ["installation", "add"]
        || prefix == ["catalogue"]
        || prefix == ["catalogue", "refresh"]
        || prefix == ["catalogue", "list"]
        || prefix == ["catalogue", "search"]
        || prefix == ["catalogue", "details"]
        || prefix == ["mod"]
        || prefix == ["mod", "list"]
        || prefix == ["mod", "state"]
        || prefix == ["installation"]
        || prefix == ["installation", "list"]
        || prefix == ["installation", "validate"]
        || prefix == ["installation", "discover"])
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
  if words == ["config", "setup"] {
    return config::setup(json_mode);
  }
  if words == ["installation", "list"] {
    return installation_list::run(json_mode);
  }
  let [group, action, rest @ ..] = words.as_slice() else {
    return bad_input();
  };
  let state = group == "mod" && action == "state";
  let lookup = group == "catalogue" && (action == "search" || action == "details");
  if state || lookup || (group == "installation" && action == "add") {
    let (first, second) = match rest {
      [name, path]
        if !rest
          .iter()
          .any(|arg| arg.as_encoded_bytes().starts_with(b"-")) =>
      {
        (name, path)
      }
      [separator, name, path] if separator == "--" => (name, path),
      _ => return bad_input(),
    };
    if lookup {
      let Some(text) = second.to_str().map(str::trim) else {
        return bad_input();
      };
      if first.is_empty() || text.is_empty() {
        return bad_input();
      }
      return catalogue::lookup(first.as_ref(), text, action == "details", json_mode);
    }
    let (name, path) = (first, second);
    if state {
      if name.is_empty() || path.is_empty() {
        return bad_input();
      }
      return inspect(name.as_ref(), Some(path.as_ref()), true, json_mode);
    }
    let Some(name) = name.to_str() else {
      return bad_input();
    };
    if name.trim().is_empty() || path.is_empty() {
      return bad_input();
    }
    return config::add(json_mode, name, path.as_ref());
  }
  if words == ["installation", "discover"] {
    return discover::run(json_mode);
  }
  let list_mods = group == "mod" && action == "list";
  if list_mods && rest.first().is_some_and(|arg| arg == "--installation") {
    let name = match &rest[1..] {
      [name] if !name.as_encoded_bytes().starts_with(b"-") => name,
      [separator, name] if separator == "--" => name,
      _ => return bad_input(),
    };
    let Some(name) = name.to_str().filter(|name| !name.trim().is_empty()) else {
      return bad_input();
    };
    return mod_list::by_name(name, json_mode);
  }
  let catalogue = group == "catalogue" && (action == "refresh" || action == "list");
  if !catalogue && !list_mods && (group != "installation" || action != "validate") {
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
  if catalogue {
    return catalogue::run(path.as_ref(), action == "refresh", json_mode);
  }
  inspect(path.as_ref(), None, list_mods, json_mode)
}

fn inspect(
  path: &std::path::Path,
  cache: Option<&std::path::Path>,
  list_mods: bool,
  json_mode: bool,
) -> ExitCode {
  match validate_game_directory(path) {
    Ok(()) if list_mods => mod_list::list(path, cache, json_mode),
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

#[test]
fn flush_failure_preserves_command_error() {
  struct FlushFails;
  impl Write for FlushFails {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
      Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
      Err(io::ErrorKind::Other.into())
    }
  }

  let status = ExitCode::from(5);
  assert_eq!(output(FlushFails, status, Pipe::Quiet, |_| Ok(())), status);
}
