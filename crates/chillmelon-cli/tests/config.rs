#[path = "../../../tests/private.rs"]
pub mod private;

use chillmelon_core::ConfigurationStore;
use private::tempdir;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(home: &Path, args: &[&str], status: i32) -> Value {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .env("HOME", home)
    .env("USERPROFILE", home)
    .arg("--json")
    .args(args)
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(status), "{output:?}");
  assert!(output.stderr.is_empty());
  let result: Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(result["schema_version"], 1);
  assert_eq!(result["ok"], status == 0);
  if status == 0 {
    result["data"].clone()
  } else {
    assert!(!result["error"]["message"].as_str().unwrap().is_empty());
    result["error"]["code"].clone()
  }
}

#[test]
fn human_commands_require_both_operands_and_print_the_id() {
  let home = tempdir().unwrap();
  let game = tempdir().unwrap();
  fs::write(game.path().join("ChilloutVR.exe"), []).unwrap();
  fs::create_dir(game.path().join("ChilloutVR_Data")).unwrap();
  let human = |args: &[&str]| {
    let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
      .env("HOME", home.path())
      .env("USERPROFILE", home.path())
      .args(args)
      .output()
      .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
  };
  assert!(human(&["config", "setup"]).contains("Created"));
  assert_eq!(
    run(home.path(), &["installation", "add", "Test"], 2),
    "invalid_arguments"
  );
  let message = human(&[
    "installation",
    "add",
    "--",
    "-Test",
    game.path().to_str().unwrap(),
  ]);
  let list = run(home.path(), &["installation", "list"], 0);
  assert!(message.contains(list["installations"][0]["id"].as_str().unwrap()));
}

#[test]
fn setup_is_explicit_and_never_replaces_a_file() {
  let home = tempdir().unwrap();
  let root = home.path();
  let file = root.join(".chillmelon/config.yaml");
  let add = ["installation", "add", "Test", "."];
  assert_eq!(run(root, &add, 2), "configuration_missing");
  assert!(!file.parent().unwrap().exists());
  let setup = ["config", "setup"];
  assert_eq!(run(root, &setup, 0), json!({"created": true}));
  assert_eq!(
    run(root, &["installation", "list"], 0)["installations"],
    json!([])
  );
  private::write_config(&file, "version: 999").unwrap();
  assert_eq!(run(root, &setup, 3), "configuration_conflict");
  assert_eq!(run(root, &add, 2), "invalid_configuration");
  assert_eq!(fs::read_to_string(file).unwrap(), "version: 999");
}

#[test]
fn registration_returns_the_saved_id_without_selecting_or_changing_the_game() {
  let home = tempdir().unwrap();
  let root = home.path();
  let game = tempdir().unwrap();
  let path = game.path().to_str().unwrap();
  run(root, &["config", "setup"], 0);
  let add = ["installation", "add", " Straße ", path];
  assert_eq!(run(root, &add, 2), "invalid_directory");
  fs::write(game.path().join("ChilloutVR.exe"), b"fixture").unwrap();
  fs::create_dir(game.path().join("ChilloutVR_Data")).unwrap();
  let data = run(root, &add, 0);
  let config = ConfigurationStore::from_home(root).load().unwrap();
  assert_eq!(config.selected_installation(), None);
  assert_eq!(config.installations().len(), 1);
  let saved = &config.installations()[0];
  assert_eq!(data["id"], saved.id().to_string());
  assert_eq!(saved.name(), "Straße");
  assert_eq!(saved.path(), game.path().canonicalize().unwrap());
  let file = root.join(".chillmelon/config.yaml");
  let before = fs::read(&file).unwrap();
  for (name, dir) in [("STRASSE", "."), ("Other", path)] {
    assert_eq!(
      run(root, &["installation", "add", name, dir], 3),
      "configuration_conflict"
    );
  }
  assert_eq!(fs::read(file).unwrap(), before);
  assert_eq!(fs::read_dir(game.path()).unwrap().count(), 2);
  assert_eq!(
    fs::read(game.path().join("ChilloutVR.exe")).unwrap(),
    b"fixture"
  );
}

#[test]
fn setup_cannot_write_through_a_regular_file() {
  let home = tempdir().unwrap();
  fs::write(home.path().join(".chillmelon"), b"keep").unwrap();
  assert_eq!(
    run(home.path(), &["config", "setup"], 1),
    "configuration_write_failed"
  );
}

#[test]
fn lock_errors_are_read_failures_for_all_config_commands() {
  let home = tempdir().unwrap();
  let root = home.path();
  let dir = root.join(".chillmelon");
  ConfigurationStore::from_home(root).setup().unwrap();
  let lock = dir.join("config.lock");
  fs::remove_file(&lock).unwrap();
  fs::create_dir(lock).unwrap();
  for args in [
    &["config", "setup"][..],
    &["installation", "add", "Test", "."],
    &["installation", "list"],
  ] {
    assert_eq!(run(root, args, 1), "configuration_read_failed");
  }
}

#[cfg(unix)]
#[test]
fn unresolved_saved_game_is_an_inspection_failure() {
  let home = tempdir().unwrap();
  let root = home.path();
  let parent = root.join("parent");
  let saved = parent.join("game");
  let new = root.join("new");
  for game in [&saved, &new] {
    fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
    fs::write(game.join("ChilloutVR.exe"), []).unwrap();
  }
  let store = ConfigurationStore::from_home(root);
  store.setup().unwrap();
  store.add_installation("Saved", saved).unwrap();
  fs::rename(&parent, root.join("moved")).unwrap();
  fs::write(parent, []).unwrap();
  assert_eq!(
    run(
      root,
      &["installation", "add", "New", new.to_str().unwrap()],
      1
    ),
    "inspection_failed"
  );
}

#[test]
fn invalid_utf8_is_rejected_without_replacing_the_configuration() {
  let home = tempdir().unwrap();
  let root = home.path();
  let file = root.join(".chillmelon/config.yaml");
  ConfigurationStore::from_home(root).setup().unwrap();
  private::write_config(&file, [0xff]).unwrap();
  for args in [
    &["installation", "list"][..],
    &["installation", "add", "Test", "."],
  ] {
    assert_eq!(run(root, args, 2), "invalid_configuration");
    assert_eq!(fs::read(&file).unwrap(), [0xff]);
  }
}

#[test]
fn closed_pipe_leaves_setup_and_registration_recoverable() {
  for json in [false, true] {
    let home = tempdir().unwrap();
    let root = home.path();
    let game = tempdir().unwrap();
    fs::write(game.path().join("ChilloutVR.exe"), []).unwrap();
    fs::create_dir(game.path().join("ChilloutVR_Data")).unwrap();
    let closed = |args: &[&str], status| {
      let (reader, writer) = std::io::pipe().unwrap();
      drop(reader);
      let mut command = Command::new(env!("CARGO_BIN_EXE_chillmelon"));
      command
        .env("HOME", root)
        .env("USERPROFILE", root)
        .args(args);
      if json {
        command.arg("--json");
      }
      let output = command.stdout(writer).output().unwrap();
      assert_eq!(output.status.code(), Some(status), "{output:?}");
      assert!(output.stderr.is_empty());
    };
    closed(&["config", "setup"], 1);
    let list = ["installation", "list"];
    assert_eq!(run(root, &list, 0)["installations"], json!([]));
    let add = ["installation", "add", "Main", game.path().to_str().unwrap()];
    closed(&add, 1);
    closed(&list, 0);
    if json {
      closed(&add, 3);
    }
    let saved = ConfigurationStore::from_home(root).load().unwrap();
    let entries = run(root, &list, 0);
    assert_eq!(
      entries["installations"],
      json!([{
        "name": "Main",
        "path": game.path().canonicalize().unwrap(),
        "id": saved.installations()[0].id().to_string()
      }])
    );
  }
}
