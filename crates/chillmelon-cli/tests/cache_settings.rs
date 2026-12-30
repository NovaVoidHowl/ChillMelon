#[path = "../../../tests/private.rs"]
pub mod private;

mod common;

use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn run(home: &Path, args: &[&str], code: i32) -> Value {
  let result = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .current_dir(home)
    .env("HOME", home)
    .env("USERPROFILE", home)
    .env_remove("SNAP_USER_DATA")
    .arg("--json")
    .args(args)
    .output()
    .unwrap();
  assert_eq!(result.status.code(), Some(code), "{args:?}: {result:?}");
  assert!(result.stderr.is_empty());
  let body: Value = serde_json::from_slice(&result.stdout).unwrap();
  assert_eq!(body["schema_version"], 1);
  body
}

#[test]
fn shared_cache_and_explicit_targets() {
  let temp = private::tempdir().unwrap();
  let home = temp.path();
  let app = home.join(".chillmelon");
  let yaml = app.join("config.yaml");
  let list = ["catalogue", "list"];
  run(home, &list, 1);
  assert_eq!(
    run(home, &["mod", "state", "--installation", "Main"], 2)["error"]["code"],
    "configuration_missing"
  );
  assert!(!app.exists());
  let default = app.join("cache/catalogue");
  let _guard = chillmelon_core::ConfigurationStore::from_home(home)
    .prepare_catalogue_directory(&default)
    .unwrap();
  chillmelon_core::refresh_catalogue_with_fetcher_at(
    default.join("catalogue.json"),
    std::time::UNIX_EPOCH,
    |_| Ok(include_str!("../../chillmelon-core/tests/fixtures/catalogue-valid.json").into()),
  );
  let before = common::snapshot(home);
  assert_eq!(run(home, &list, 0)["data"]["state"], "stale");
  run(home, &["catalogue", "search", "--", "--json"], 0);
  run(home, &["catalogue", "details", "42"], 0);
  assert_eq!(common::snapshot(home), before);
  let custom = home.join("custom");
  private::write_config(
    &yaml,
    format!(
      "version: 1\ninstallations: []\ncatalogue_cache_directory: '{}' # keep\n",
      custom.display()
    ),
  )
  .unwrap();
  let before = common::snapshot(home);
  run(home, &list, 1);
  run(
    home,
    &[
      "catalogue",
      "list",
      "--cache-directory",
      default.to_str().unwrap(),
    ],
    0,
  );
  assert_eq!(common::snapshot(home), before);
  fs::rename(default, custom).unwrap();
  let game = home.join("game");
  fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
  fs::write(game.join("ChilloutVR.exe"), []).unwrap();
  run(home, &["installation", "add", "Straße", "game"], 0);
  assert!(fs::read_to_string(&yaml).unwrap().contains("# keep"));
  let before = common::snapshot(home);
  let state = run(home, &["mod", "state", "--installation", " STRASSE "], 0);
  assert_eq!(state["data"]["catalogue"]["state"], "stale");
  assert_eq!(
    state["data"]["catalogue"],
    run(home, &["mod", "state", "game"], 0)["data"]["catalogue"]
  );
  run(home, &["mod", "state", "--installation", "absent"], 2);
  let other = run(
    home,
    &[
      "mod",
      "state",
      "--installation",
      "Straße",
      "--cache-directory",
      "absent",
    ],
    0,
  );
  assert_eq!(other["data"]["catalogue"]["state"], "unavailable");
  run(home, &["catalogue", "refresh", "game/cache"], 2);
  assert_eq!(common::snapshot(home), before);
  fs::remove_file(game.join("ChilloutVR.exe")).unwrap();
  let error = run(home, &["catalogue", "refresh", "game/cache"], 2);
  assert_eq!(error["error"]["code"], "invalid_directory");
  assert!(!game.join("cache").exists());
  fs::write(game.join("ChilloutVR.exe"), []).unwrap();
  private::write_config(
    &yaml,
    "version: 1\ninstallations: []\ncatalogue_cache_directory: relative\n",
  )
  .unwrap();
  assert_eq!(
    run(home, &list, 2)["error"]["code"],
    "invalid_configuration"
  );
  run(home, &["catalogue", "list", "custom"], 0);
  run(home, &["catalogue", "refresh"], 2);
  run(home, &["catalogue", "refresh", "custom"], 2);
  run(
    home,
    &["mod", "state", "game", "--cache-directory", "custom"],
    0,
  );
  for args in [
    &["catalogue", "list", "custom", "--cache-directory", "other"][..],
    &["mod", "state", "game", "--installation", "Main"],
    &[
      "catalogue",
      "list",
      "--cache-directory",
      "a",
      "--cache-directory",
      "b",
    ],
  ] {
    assert_eq!(run(home, args, 2)["error"]["code"], "invalid_arguments");
  }
}

#[cfg(unix)]
#[test]
fn first_refresh_keeps_the_application_directory_private() {
  use std::os::unix::fs::PermissionsExt;
  let home = private::tempdir().unwrap();
  let store = chillmelon_core::ConfigurationStore::from_home(home.path());
  let app = home.path().join(".chillmelon");
  let refresh = || {
    let path = store.catalogue_directory(None).join("catalogue.json");
    chillmelon_core::refresh_catalogue_with_fetcher_at(&path, std::time::UNIX_EPOCH, |_| {
      Ok(include_str!("../../chillmelon-core/tests/fixtures/catalogue-valid.json").into())
    });
    assert!(path.is_file());
    assert!(!app.join("config.yaml").exists());
    assert!(!app.join("config.lock").exists());
  };
  let mode = || app.metadata().unwrap().permissions().mode() & 0o777;
  refresh();
  assert_eq!(mode(), 0o700);
  fs::set_permissions(&app, fs::Permissions::from_mode(0o750)).unwrap();
  refresh();
  assert_eq!(mode(), 0o750);
}
