#[cfg(target_os = "linux")]
use serde_json::json;
use std::process::Command;

#[test]
fn discover_help_and_invalid_input() {
  for (arg, status) in [("--help", 0), ("extra", 2), ("--json", 2)] {
    let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
      .args(["installation", "discover", arg, "--json"])
      .output()
      .unwrap();
    assert_eq!(output.status.code(), Some(status));
    assert!(output.stderr.is_empty());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["schema_version"], 1);
    if status == 0 {
      assert!(
        result["data"]["help"]
          .as_str()
          .unwrap()
          .contains("installation discover")
      );
    } else {
      assert_eq!(result["error"]["code"], "invalid_arguments");
    }
  }
}

#[cfg(target_os = "linux")]
#[test]
fn partial_scan_keeps_paths_and_issues() {
  use std::fs;
  let home = tempfile::Builder::new()
    .prefix("test\n\x1b[31m")
    .tempdir()
    .unwrap();
  let root = home.path().join(".steam/steam");
  let apps = root.join("steamapps");
  let game = apps.join("common/CVR");
  fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
  fs::write(game.join("ChilloutVR.exe"), b"fixture").unwrap();
  fs::write(
    apps.join("libraryfolders.vdf"),
    format!(
      r#""libraryfolders" {{ "0" {{ "path" "{}" }} "1" {{ "path" "relative" }} }}"#,
      root.display()
    ),
  )
  .unwrap();
  fs::write(
    apps.join("appmanifest_661130.acf"),
    r#""AppState" { "appid" "661130" "installdir" "CVR" }"#,
  )
  .unwrap();
  let mut command = Command::new(env!("CARGO_BIN_EXE_chillmelon"));
  command
    .env_remove("SNAP_USER_DATA")
    .env("HOME", home.path())
    .env("XDG_DATA_HOME", home.path())
    .args(["installation", "discover"]);
  let human = command.output().unwrap();
  assert!(human.status.success());
  let text = String::from_utf8(human.stdout).unwrap();
  assert!(text.contains(r"test\n\u{1b}[31m"));
  assert_eq!(text.lines().count(), 2);
  assert!(!text.contains('\x1b'));
  assert!(text.contains("relative"));
  let output = command.arg("--json").output().unwrap();
  assert!(output.status.success());
  assert!(output.stderr.is_empty());
  let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(result["schema_version"], 1);
  assert_eq!(result["ok"], true);
  assert_eq!(result["data"]["installations"], json!([game]));
  assert!(
    result["data"]["issues"][0]
      .as_str()
      .unwrap()
      .contains("relative")
  );
  assert!(!home.path().join(".chillmelon").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn empty_home_is_a_complete_empty_scan() {
  let home = tempfile::tempdir().unwrap();
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .env_clear()
    .env("HOME", home.path())
    .args(["installation", "discover", "--json"])
    .output()
    .unwrap();
  assert!(output.status.success());
  assert_eq!(
    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
    json!({"schema_version": 1, "ok": true, "data": {"installations": [], "issues": []}})
  );
  assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}
