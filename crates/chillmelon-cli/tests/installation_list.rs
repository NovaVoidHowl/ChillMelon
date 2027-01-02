#[path = "../../../tests/private.rs"]
pub mod private;

use chillmelon_core::ConfigurationStore;
use private::tempdir;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(home: &Path, args: &[&str], status: i32) -> String {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .env("HOME", home)
    .env("USERPROFILE", home)
    .args(["installation", "list"])
    .args(args)
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(status), "{output:?}");
  if status != 0 && !args.contains(&"--json") {
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
  } else {
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
  }
}

fn result(home: &Path, status: i32) -> Value {
  let value: Value = serde_json::from_str(&run(home, &["--json"], status)).unwrap();
  assert_eq!(value["schema_version"], 1);
  assert_eq!(value["ok"], status == 0);
  value
}

#[test]
fn missing_and_invalid_configuration_stay_untouched() {
  let home = tempdir().unwrap();
  let root = home.path();
  let dir = root.join(".chillmelon");
  let help = run(root, &["--help"], 0);
  assert!(help.contains("installation list"));
  assert!(help.contains("config.lock"));
  assert!(run(root, &["extra"], 2).contains("--help"));
  assert!(run(root, &[], 2).contains("setup"));
  assert_eq!(result(root, 2)["error"]["code"], "configuration_missing");
  assert!(!dir.exists());

  ConfigurationStore::from_home(root).setup().unwrap();
  let file = dir.join("config.yaml");
  private::write_config(&file, "version: 999").unwrap();
  assert!(run(root, &[], 2).contains("999"));
  assert_eq!(result(root, 2)["error"]["code"], "invalid_configuration");
  assert_eq!(fs::read_to_string(file).unwrap(), "version: 999");
}

#[test]
fn lists_all_saved_entries_even_when_one_is_selected() {
  let home = tempdir().unwrap();
  let root = home.path();
  let dir = root.join(".chillmelon");
  ConfigurationStore::from_home(root).setup().unwrap();
  let file = dir.join("config.yaml");
  private::write_config(&file, "version: 1\ninstallations: []\n").unwrap();
  assert!(run(root, &[], 0).contains("No saved installations"));
  assert_eq!(result(root, 0)["data"]["installations"], json!([]));
  private::write_config(
    &file,
    json!({"version":1,"installations":[],"selected_installation":"550e8400-e29b-41d4-a716-446655440000"}).to_string(),
  )
  .unwrap();
  assert_eq!(result(root, 2)["error"]["code"], "invalid_configuration");

  let mut entries = json!([
    {"id":"550e8400-e29b-41d4-a716-446655440000","name":"Main game","path":root.join("one")},
    {"id":"550e8400-e29b-41d4-a716-446655440001","name":"Other","path":root.join("two")}
  ]);
  let source =
    json!({"version":1,"installations":entries,"selected_installation":entries[1]["id"]})
      .to_string();
  private::write_config(&file, &source).unwrap();
  assert_eq!(result(root, 0)["data"]["installations"], entries);
  let text = run(root, &[], 0);
  for entry in entries.as_array().unwrap() {
    for key in ["id", "name", "path"] {
      assert!(text.contains(entry[key].as_str().unwrap()));
    }
    assert!(!Path::new(entry["path"].as_str().unwrap()).exists());
  }
  assert_eq!(fs::read_to_string(&file).unwrap(), source);

  entries[0]["name"] = json!("Main\n\x1b[31m");
  entries[0]["path"] = json!(root.join("one\tgame"));
  private::write_config(
    file,
    json!({"version":1,"installations":entries}).to_string(),
  )
  .unwrap();
  let text = run(root, &[], 0);
  assert!(text.contains(r"Main\n\u{1b}[31m"));
  assert!(text.contains(r"one\tgame"));
  assert_eq!(result(root, 0)["data"]["installations"], entries);
}
