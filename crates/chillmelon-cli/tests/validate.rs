use serde_json::{Value, json};
use std::fs;
use std::process::{Command, Output};
use tempfile::tempdir;

fn run(args: &[&str], status: i32) -> Output {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(args)
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(status), "{output:?}");
  output
}

fn result(args: &[&str], status: i32) -> Value {
  let output = run(args, status);
  assert!(output.stderr.is_empty());
  serde_json::from_slice(&output.stdout).unwrap()
}

fn check_error(value: Value, code: &str) {
  assert_eq!(value["schema_version"], 1);
  assert_eq!(value["ok"], false);
  assert_eq!(value["error"]["code"], code);
  assert!(!value["error"]["message"].as_str().unwrap().is_empty());
  assert!(value.get("data").is_none());
}

#[test]
fn valid_game_is_unchanged() {
  let dir = tempdir().unwrap();
  let game = dir.path();
  fs::write(game.join("ChilloutVR.exe"), b"fixture").unwrap();
  fs::create_dir(game.join("ChilloutVR_Data")).unwrap();
  let path = game.to_str().unwrap();
  let output = run(&["installation", "validate", path], 0);
  assert!(String::from_utf8(output.stdout).unwrap().contains("Valid"));
  assert_eq!(
    result(&["installation", "validate", path, "--json"], 0),
    json!({"schema_version": 1, "ok": true, "data": {"valid": true}})
  );
  assert_eq!(fs::read_dir(game).unwrap().count(), 2);
  assert_eq!(fs::read(game.join("ChilloutVR.exe")).unwrap(), b"fixture");
}

#[test]
fn empty_game_directory_is_invalid_input() {
  let dir = tempdir().unwrap();
  let path = dir.path().to_str().unwrap();
  let output = run(&["installation", "validate", path], 2);
  assert!(
    String::from_utf8(output.stderr)
      .unwrap()
      .contains("ChilloutVR.exe")
  );
  check_error(
    result(&["--json", "installation", "validate", path], 2),
    "invalid_directory",
  );
  assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn bad_arguments_use_the_requested_format() {
  assert!(!run(&[], 2).stderr.is_empty());
  for args in [
    &["installation", "validate", "--json"][..],
    &["unknown", "--json"],
    &["installation", "validate", "--bad", "--json"],
    &["--json", "installation", "validate", "a", "b"],
    &["--json", "--json", "installation", "validate", "."],
  ] {
    check_error(result(args, 2), "invalid_arguments");
  }
}

#[test]
fn help_and_version() {
  let help = run(&["installation", "validate", "--help"], 0);
  assert!(
    String::from_utf8(help.stdout)
      .unwrap()
      .contains("installation validate <path>")
  );
  let version = run(&["--version"], 0);
  assert!(
    String::from_utf8(version.stdout)
      .unwrap()
      .contains(env!("CARGO_PKG_VERSION"))
  );
}

#[cfg(unix)]
#[test]
fn inspection_error_is_distinct_from_invalid_input() {
  let dir = tempdir().unwrap();
  let link = dir.path().join("loop");
  std::os::unix::fs::symlink(&link, &link).unwrap();
  check_error(
    result(
      &[
        "installation",
        "validate",
        "--json",
        "--",
        link.to_str().unwrap(),
      ],
      1,
    ),
    "inspection_failed",
  );
}
