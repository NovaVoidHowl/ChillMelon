#[path = "../../../tests/private.rs"]
pub mod private;

mod common;

use chillmelon_core::ConfigurationStore;
use common::snapshot;
use private::tempdir;
use serde_json::Value;
use std::fs;
use std::process::{Command, Output};

fn run(args: &[&str], status: i32) -> Output {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["mod", "list"])
    .args(args)
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(status), "{output:?}");
  output
}

fn result(args: &[&str], status: i32) -> Value {
  let output = run(args, status);
  assert!(output.stderr.is_empty());
  let value: Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(value["schema_version"], 1);
  assert_eq!(value["ok"], status == 0);
  value
}

#[test]
fn lists_files_and_scan_issues_without_writes() {
  let dir = tempdir().unwrap();
  let root = dir.path();
  fs::write(root.join("ChilloutVR.exe"), b"fixture").unwrap();
  fs::create_dir(root.join("ChilloutVR_Data")).unwrap();
  fs::create_dir(root.join("Mods")).unwrap();
  fs::write(root.join("Plugins"), b"file").unwrap();
  for name in ["z.DLL", "a.dll", "skip.txt"] {
    fs::write(root.join("Mods").join(name), b"invalid").unwrap();
  }
  fs::write(root.join("Mods/z\u{2028}.DLL"), b"invalid").unwrap();
  let path = root.to_str().unwrap();
  let before = snapshot(root);
  let human = String::from_utf8(run(&[path], 0).stdout).unwrap();
  assert_eq!(snapshot(root), before);
  for text in [
    "a.dll",
    "z.DLL",
    "malformed",
    "not_directory",
    "missing",
    "unavailable",
  ] {
    assert!(human.contains(text), "{human}");
  }
  assert!(!human.contains('\u{2028}'));
  assert!(human.contains(r"z\u{2028}.DLL"));
  let data = &result(&[path, "--json"], 0)["data"];
  assert_eq!(snapshot(root), before);
  assert_eq!(data["identification"], "unavailable");
  assert_eq!(data["files"].as_array().unwrap().len(), 3);
  let first = &data["files"][0];
  assert_eq!(
    first["path"],
    root.join("Mods").join("a.dll").to_str().unwrap()
  );
  assert_eq!(first["inspection"], "malformed");
  assert!(!first["error"].as_str().unwrap().is_empty());
  assert_eq!(data["issues"].as_array().unwrap().len(), 5);
  assert_eq!(data["issues"][0]["kind"], "missing");
  assert_eq!(data["issues"][2]["kind"], "not_directory");
}

#[test]
fn requires_one_valid_game_path() {
  let dir = tempdir().unwrap();
  let path = dir.path().to_str().unwrap();
  for args in [&["--json"][..], &["", "--json"], &[path, path, "--json"]] {
    assert_eq!(result(args, 2)["error"]["code"], "invalid_arguments");
  }
  assert_eq!(
    result(&[path, "--json"], 2)["error"]["code"],
    "invalid_directory"
  );
  assert!(!run(&[path], 2).stderr.is_empty());
  assert!(
    result(&["--help", "--json"], 0)["data"]["help"]
      .as_str()
      .unwrap()
      .contains("mod list <game-path>")
  );
}

fn decode_compiler_fixture() -> Vec<u8> {
  let encoded = include_str!("../../chillmelon-core/tests/fixtures/compiler_fixture.hex");
  let mut lines = encoded.lines();
  let mut bytes = vec![0; lines.next().unwrap().parse().unwrap()];
  for line in lines {
    let (offset, hex) = line.split_once(':').unwrap();
    let offset = usize::from_str_radix(offset, 16).unwrap();
    for (index, pair) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
      let text = std::str::from_utf8(pair).unwrap();
      bytes[offset + index] = u8::from_str_radix(text, 16).unwrap();
    }
  }
  bytes
}

#[test]
fn reports_metadata_and_duplicates_without_catalogue_claims() {
  let dir = tempdir().unwrap();
  let root = dir.path();
  fs::write(root.join("ChilloutVR.exe"), b"fixture").unwrap();
  fs::create_dir(root.join("ChilloutVR_Data")).unwrap();
  fs::create_dir_all(root.join("Plugins/Retired")).unwrap();
  let dll = decode_compiler_fixture();
  for name in ["one.dll", "two.dll"] {
    fs::write(root.join("Plugins/Retired").join(name), &dll).unwrap();
  }
  let path = root.to_str().unwrap();
  let data = &result(&["--json", path], 0)["data"];
  assert_eq!(data["files"][0]["metadata"][0]["name"], "Compiled Fixture");
  assert_eq!(data["conflicts"][0]["paths"].as_array().unwrap().len(), 2);
  let human = String::from_utf8(run(&[path], 0).stdout).unwrap();
  assert!(human.contains("Compiled Fixture"));
  assert!(human.contains("Conflict"));
  assert!(!human.contains("unmatched"));
}

#[test]
fn help_aligns_full_commands_and_options() {
  let result = result(&["--help", "--json"], 0);
  let help = result["data"]["help"].as_str().unwrap();
  assert!(help.contains("mod list --installation <name>"));
  let rows = help.split_once("Commands:\n").unwrap().1;
  let mut lines = rows.lines().filter(|line| line.starts_with("  "));
  for command in [
    "config setup",
    "installation discover",
    "installation validate",
    "installation add",
    "installation list",
    "mod list",
    "mod state",
    "catalogue refresh",
    "catalogue list",
    "catalogue search",
    "catalogue details",
    "--cache-directory",
    "--json",
    "-h, --help",
    "-V, --version",
  ] {
    let line = lines.next().unwrap();
    assert!(line.starts_with(&format!("  {command:<23}")));
    assert!(!line[25..].starts_with(' '));
  }
  assert!(lines.next().is_none());
}

#[test]
fn explicit_names_use_the_same_scan_as_paths() {
  let dir = tempdir().unwrap();
  let home = dir.path();
  let query = |args: &[&str], status| {
    let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
      .env("HOME", home)
      .env("USERPROFILE", home)
      .env_remove("SNAP_USER_DATA")
      .current_dir(home)
      .args(["mod", "list", "--json"])
      .args(args)
      .output()
      .unwrap();
    assert_eq!(output.status.code(), Some(status), "{args:?}: {output:?}");
    assert!(output.stderr.is_empty());
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["ok"], status == 0);
    value
  };
  let named = ["--installation", "Main"];
  assert_eq!(query(&named, 2)["error"]["code"], "configuration_missing");
  let config = home.join(".chillmelon/config.yaml");
  ConfigurationStore::from_home(home).setup().unwrap();
  private::write_config(&config, "version: 999").unwrap();
  assert_eq!(query(&named, 2)["error"]["code"], "invalid_configuration");
  let first = home.join("--installation");
  let second = home.join("second");
  for game in [&first, &second] {
    fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
    fs::write(game.join("ChilloutVR.exe"), b"fixture").unwrap();
  }
  let source = serde_json::json!({
    "version": 1,
    "installations": [
      {"id":"550e8400-e29b-41d4-a716-446655440000","name":"Straße One","path":first},
      {"id":"550e8400-e29b-41d4-a716-446655440001","name":"--json","path":second}
    ],
    "selected_installation":"550e8400-e29b-41d4-a716-446655440001"
  })
  .to_string();
  private::write_config(&config, &source).unwrap();
  assert_eq!(query(&named, 2)["error"]["code"], "installation_not_found");
  assert_eq!(
    query(&["--installation", " STRASSE ONE "], 0),
    query(&[first.to_str().unwrap()], 0)
  );
  assert_eq!(
    query(&["--installation", "--", "--json"], 0),
    query(&[second.to_str().unwrap()], 0)
  );
  query(&["--", "--installation"], 0);
  for args in [
    &["--installation"][..],
    &["--installation", " "],
    &["--installation", "-x"],
    &["--installation", "--"],
    &["--installation", "Main", "extra"],
    &["path", "--installation", "Main"],
    &["--installation", "--installation", "Main"],
  ] {
    assert_eq!(query(args, 2)["error"]["code"], "invalid_arguments");
  }
  fs::remove_file(first.join("ChilloutVR.exe")).unwrap();
  assert_eq!(
    query(&["--installation", "Straße One"], 2)["error"]["code"],
    "invalid_directory"
  );
  assert_eq!(fs::read_to_string(config).unwrap(), source);
}
