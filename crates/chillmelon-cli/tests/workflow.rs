#[path = "../../../tests/private.rs"]
pub mod private;

mod common;

use chillmelon_core::ConfigurationStore;
use common::snapshot;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(home: &Path, args: &[&str], status: i32) -> Value {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .env("HOME", home)
    .env("USERPROFILE", home)
    .env("XDG_DATA_HOME", home)
    .env_remove("SNAP_USER_DATA")
    .args(args)
    .arg("--json")
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(status), "{args:?}: {output:?}");
  assert!(output.stderr.is_empty());
  let result: Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(result["schema_version"], 1);
  assert_eq!(result["ok"], status == 0);
  if status == 0 {
    assert!(result.get("error").is_none());
  } else {
    assert!(result.get("data").is_none());
    assert_eq!(result["error"]["code"], "invalid_arguments");
    assert!(!result["error"]["message"].as_str().unwrap().is_empty());
  }
  result
}

#[test]
fn saved_selection_never_replaces_an_explicit_target() {
  let temp = private::tempdir().unwrap();
  let home = temp.path();
  let apps = home.join(".steam/steam/steamapps");
  let game = apps.join("common/Test Game");
  let selected = home.join("Selected");
  for (root, name) in [(&game, "target.dll"), (&selected, "other.dll")] {
    fs::create_dir_all(root.join("ChilloutVR_Data")).unwrap();
    fs::create_dir(root.join("Mods")).unwrap();
    fs::write(root.join("Mods").join(name), b"fixture").unwrap();
  }
  // Only the explicit target should pass validation.
  fs::write(game.join("ChilloutVR.exe"), b"fixture").unwrap();
  let before = snapshot(&game);
  let other = snapshot(&selected);
  let config = home.join(".chillmelon/config.yaml");
  ConfigurationStore::from_home(home).setup().unwrap();
  let source = json!({
    "version": 1,
    "installations": [
      {"id":"550e8400-e29b-41d4-a716-446655440000","name":"Target","path":game},
      {"id":"550e8400-e29b-41d4-a716-446655440001","name":"Selected","path":selected}
    ],
    "selected_installation":"550e8400-e29b-41d4-a716-446655440001"
  })
  .to_string();
  private::write_config(&config, &source).unwrap();

  let saved = run(home, &["installation", "list"], 0);
  let target = saved["data"]["installations"][0]["path"].as_str().unwrap();
  assert_eq!(Path::new(target), game);
  // Windows discovery reads the host registry, outside the temporary home.
  #[cfg(target_os = "linux")]
  {
    fs::write(
      apps.join("libraryfolders.vdf"),
      format!(
        r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
        apps.parent().unwrap().display()
      ),
    )
    .unwrap();
    fs::write(
      apps.join("appmanifest_661130.acf"),
      r#""AppState" { "appid" "661130" "installdir" "Test Game" }"#,
    )
    .unwrap();
    let discovered = run(home, &["installation", "discover"], 0);
    assert_eq!(discovered["data"]["installations"], json!([target]));
    assert_eq!(discovered["data"]["issues"], json!([]));
  }

  run(home, &["installation", "validate"], 2);
  run(home, &["mod", "list"], 2);
  let valid = run(home, &["installation", "validate", target], 0);
  assert_eq!(valid["data"]["valid"], true);
  let mods = run(home, &["mod", "list", target], 0);
  let files = mods["data"]["files"].as_array().unwrap();
  assert_eq!(files.len(), 1);
  assert_eq!(
    files[0]["path"],
    json!(game.join("Mods").join("target.dll"))
  );
  assert_eq!(snapshot(&game), before);
  assert_eq!(snapshot(&selected), other);
  assert_eq!(fs::read_to_string(config).unwrap(), source);
}
