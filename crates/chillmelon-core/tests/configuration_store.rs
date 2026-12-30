#[path = "../../../tests/private.rs"]
pub mod private;

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

use chillmelon_core::{ConfigurationError, ConfigurationStore, ConfigurationStoreError};
use private::tempdir;
use uuid::Uuid;

#[cfg(target_os = "linux")]
#[test]
fn rejects_redirected_lock_and_preserves_target() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let lock = home.path().join(".chillmelon/config.lock");
  let target = home.path().join("outside");
  fs::remove_file(&lock).unwrap();
  std::os::unix::fs::symlink(&target, lock).unwrap();
  assert!(store.snapshot().is_err());
  assert!(store.load().is_err());
  assert!(!target.exists());
}

#[cfg(windows)]
#[test]
fn refuses_setup_through_a_junction() {
  use std::os::windows::process::CommandExt;
  let parent = tempdir().unwrap();
  let home = parent.path().join("home");
  let alias = parent.path().join("alias");
  fs::create_dir(&home).unwrap();
  assert!(
    Command::new("cmd.exe")
      .args(["/d", "/c"])
      .raw_arg("mklink /J \"%TEST_ALIAS%\" \"%TEST_HOME%\"")
      .env("TEST_ALIAS", &alias)
      .env("TEST_HOME", &home)
      .status()
      .unwrap()
      .success()
  );
  assert!(ConfigurationStore::from_home(alias).setup().is_err());
  assert!(!home.join(".chillmelon").exists());
}

#[cfg(windows)]
#[test]
fn refuses_untrusted_windows_configuration_access() {
  for name in [
    ".chillmelon",
    ".chillmelon/config.yaml",
    ".chillmelon/config.lock",
  ] {
    let home = tempdir().unwrap();
    let store = ConfigurationStore::from_home(home.path());
    store.setup().unwrap();
    assert!(
      Command::new("icacls")
        .arg(home.path().join(name))
        .args(["/grant", "*S-1-1-0:F"])
        .status()
        .unwrap()
        .success()
    );
    assert!(store.snapshot().is_err());
    assert!(store.load().is_err());
  }
}

#[cfg(target_os = "linux")]
#[test]
fn setup_never_follows_a_home_link() {
  let home = tempdir().unwrap();
  let alias = home.path().join("alias");
  std::os::unix::fs::symlink(home.path(), &alias).unwrap();
  assert!(ConfigurationStore::from_home(alias).setup().is_err());
  assert!(!home.path().join(".chillmelon").exists());
}

#[test]
fn refuses_extra_links_to_settings_or_lock() {
  for name in ["config.yaml", "config.lock"] {
    let home = tempdir().unwrap();
    let store = ConfigurationStore::from_home(home.path());
    store.setup().unwrap();
    let file = home.path().join(".chillmelon").join(name);
    let other = home.path().join("other");
    fs::hard_link(&file, &other).unwrap();
    assert!(store.snapshot().is_err());
    assert!(store.load().is_err());
    assert!(store.set_theme(chillmelon_core::ThemeChoice::Dark).is_err());
    fs::remove_file(other).unwrap();
    store.load().unwrap();
  }
}

#[cfg(target_os = "linux")]
#[test]
fn refuses_writable_paths_without_repairing_them() {
  use std::os::unix::fs::PermissionsExt;
  for name in [
    "",
    ".chillmelon",
    ".chillmelon/config.yaml",
    ".chillmelon/config.lock",
  ] {
    let home = tempdir().unwrap();
    let store = ConfigurationStore::from_home(home.path());
    store.setup().unwrap();
    let file = home.path().join(name);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(store.snapshot().is_err());
    assert!(store.set_theme(chillmelon_core::ThemeChoice::Dark).is_err());
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o777);
  }
}

fn game(path: &Path) {
  fs::create_dir_all(path.join("ChilloutVR_Data")).unwrap();
  fs::write(path.join("ChilloutVR.exe"), "fixture").unwrap();
}

#[test]
fn setup_is_explicit_and_never_overwrites_existing_configuration() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  assert!(matches!(
    store.load(),
    Err(ConfigurationStoreError::Configuration(
      ConfigurationError::Missing { .. }
    ))
  ));
  assert!(matches!(
    store.add_installation("Example", home.path()),
    Err(ConfigurationStoreError::Configuration(
      ConfigurationError::Missing { .. }
    ))
  ));
  assert!(matches!(
    store.select_installation(Uuid::nil()),
    Err(ConfigurationStoreError::Configuration(
      ConfigurationError::Missing { .. }
    ))
  ));
  assert!(!home.path().join(".chillmelon").exists());
  store.setup().unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  let config = store.load().unwrap();
  assert!(config.installations().is_empty());
  assert!(config.selected_installation().is_none());
  let before = fs::read(&path).unwrap();
  assert!(matches!(
    store.setup(),
    Err(ConfigurationStoreError::Conflict { .. })
  ));
  assert_eq!(fs::read(path).unwrap(), before);
}

#[cfg(windows)]
#[test]
fn setup_marks_the_directory_hidden() {
  use std::os::windows::fs::MetadataExt;
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  assert_ne!(
    fs::metadata(home.path().join(".chillmelon"))
      .unwrap()
      .file_attributes()
      & 2,
    0
  );
}

#[cfg(windows)]
#[test]
fn update_reports_error_when_config_is_open_without_delete_sharing() {
  use std::os::windows::fs::OpenOptionsExt;
  use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
  use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let game_path = home.path().join("game");
  game(&game_path);
  let id = store.add_installation("Original", &game_path).unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  let original = fs::read(&path).unwrap();
  let original_configuration = store.load().unwrap();

  let handle = OpenOptions::new()
    .read(true)
    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
    .open(&path)
    .unwrap();
  let error = store.rename_installation(id, "Updated").unwrap_err();
  match error {
    ConfigurationStoreError::Io {
      action,
      path: error_path,
      source,
    } => {
      println!("Windows configuration replacement error: {source}");
      assert_eq!(action, "cannot replace configuration");
      assert_eq!(error_path, path);
      assert_eq!(source.raw_os_error(), Some(ERROR_ACCESS_DENIED as i32));
    }
    other => panic!("expected a Windows replacement error, got {other:?}"),
  }
  assert_eq!(fs::read(&path).unwrap(), original);
  assert_eq!(store.load().unwrap(), original_configuration);

  drop(handle);
  store.rename_installation(id, "Updated").unwrap();
  assert_eq!(store.load().unwrap().installations()[0].name(), "Updated");
}

#[test]
fn adding_and_selecting_installations_validates_and_preserves_comments() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  private::write_config(&path, "# top comment\nversion: 1  # version comment\ninstallations: [] # games\nselected_installation: null # choice\n# trailing comment\n").unwrap();
  store.set_theme(chillmelon_core::ThemeChoice::Dark).unwrap();
  let first = home.path().join("game # 'one'");
  let second = home.path().join("game two");
  game(&first);
  game(&second);
  let id = store.add_installation("  Straße  ", &first).unwrap();
  let second_id = store.add_installation("Second", &second).unwrap();
  assert_ne!(id, second_id);
  store.rename_installation(second_id, "  Another  ").unwrap();
  store.select_installation(id).unwrap();
  let config = store.load().unwrap();
  assert_eq!(config.theme(), chillmelon_core::ThemeChoice::Dark);
  assert_eq!(config.installations().len(), 2);
  assert_eq!(config.installations()[0].id(), id);
  assert_eq!(config.installations()[0].name(), "Straße");
  assert_eq!(config.installations()[1].name(), "Another");
  assert_eq!(
    config.installations()[0].path(),
    fs::canonicalize(first).unwrap()
  );
  assert_eq!(config.selected_installation(), Some(id));
  let output = fs::read_to_string(path).unwrap();
  for comment in [
    "# top comment",
    "# version comment",
    "# games",
    "# choice",
    "# trailing comment",
  ] {
    assert!(output.contains(comment), "lost {comment}: {output}");
  }
}

#[test]
fn rejects_conflicting_or_invalid_additions_without_modifying_configuration() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  let first = home.path().join("game");
  let second = home.path().join("other");
  game(&first);
  game(&second);
  store.add_installation("Straße", &first).unwrap();
  let before = fs::read(&path).unwrap();
  for (name, game_path) in [
    ("STRASSE", second.as_path()),
    ("other", first.as_path()),
    ("   ", second.as_path()),
    ("invalid", home.path()),
  ] {
    assert!(store.add_installation(name, game_path).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
  }
  assert!(store.select_installation(Uuid::nil()).is_err());
  assert!(store.rename_installation(Uuid::nil(), "Missing").is_err());
  assert!(
    store
      .rename_installation(store.load().unwrap().installations()[0].id(), " ")
      .is_err()
  );
  assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn missing_saved_installation_does_not_block_additions_or_duplicate_checks() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let missing = home.path().join("missing");
  let existing = home.path().join("existing");
  let new = home.path().join("new");
  for path in [&missing, &existing, &new] {
    game(path);
  }
  let missing_id = store.add_installation("Missing", &missing).unwrap();
  store.add_installation("Existing", &existing).unwrap();
  fs::remove_dir_all(&missing).unwrap();

  assert!(matches!(
    store.add_installation("Duplicate", &existing),
    Err(ConfigurationStoreError::Conflict { detail, .. })
      if detail.contains("already registered")
  ));
  let new_id = store.add_installation("New", &new).unwrap();
  let config = store.load().unwrap();
  assert_eq!(config.installations().len(), 3);
  assert_eq!(config.installations()[0].id(), missing_id);
  assert_eq!(config.installations()[2].id(), new_id);
}

#[cfg(unix)]
#[test]
fn inaccessible_saved_path_errors_other_than_not_found_are_reported() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let parent = home.path().join("parent");
  let existing = parent.join("game");
  let new = home.path().join("new");
  game(&existing);
  game(&new);
  store.add_installation("Existing", &existing).unwrap();
  fs::remove_dir_all(&parent).unwrap();
  fs::write(&parent, b"not a directory").unwrap();
  let before = fs::read(home.path().join(".chillmelon/config.yaml")).unwrap();
  assert!(matches!(
    store.add_installation("New", &new),
    Err(ConfigurationStoreError::Resolution {
      action: "cannot resolve saved installation",
      ..
    })
  ));
  assert_eq!(
    fs::read(home.path().join(".chillmelon/config.yaml")).unwrap(),
    before
  );
}

#[test]
fn renaming_keeps_identity_and_rejects_names_used_by_another_installation() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let first = home.path().join("first");
  let second = home.path().join("second");
  game(&first);
  game(&second);
  let first_id = store.add_installation("First", &first).unwrap();
  let second_id = store.add_installation("Straße", &second).unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  let before = fs::read(&path).unwrap();
  assert!(store.rename_installation(first_id, "STRASSE").is_err());
  assert_eq!(fs::read(path).unwrap(), before);
  store.rename_installation(first_id, " FIRST ").unwrap();
  let configuration = store.load().unwrap();
  assert_eq!(configuration.installations()[0].id(), first_id);
  assert_eq!(configuration.installations()[0].name(), "FIRST");
  assert_eq!(configuration.installations()[1].id(), second_id);
}

#[test]
fn selecting_revalidates_the_saved_installation() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let game_path = home.path().join("game");
  game(&game_path);
  let id = store.add_installation("Game", &game_path).unwrap();
  fs::remove_file(game_path.join("ChilloutVR.exe")).unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  let before = fs::read(&path).unwrap();
  assert!(store.select_installation(id).is_err());
  assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn refuses_to_update_unrecognised_or_malformed_configuration() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  let game_path = home.path().join("game");
  game(&game_path);
  for text in [
    "version: 1\ninstallations: []\nunknown: true\n",
    "version: [\n",
  ] {
    private::write_config(&path, text).unwrap();
    assert!(store.add_installation("Example", &game_path).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
  }
}

#[cfg(unix)]
#[test]
fn refuses_to_replace_a_symbolic_link_to_configuration() {
  use std::os::unix::fs::symlink;
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  let target = home.path().join("other.yaml");
  fs::rename(&path, &target).unwrap();
  symlink(&target, &path).unwrap();
  let original = fs::read(&target).unwrap();
  let game_path = home.path().join("game");
  game(&game_path);
  assert!(store.add_installation("Example", game_path).is_err());
  assert!(fs::symlink_metadata(path).unwrap().file_type().is_symlink());
  assert_eq!(fs::read(target).unwrap(), original);
}

#[test]
fn worker_add_installation() {
  let Some(home) = std::env::var_os("CHILLMELON_TEST_HOME") else {
    return;
  };
  let name = std::env::var("CHILLMELON_TEST_NAME").unwrap();
  let home = Path::new(&home);
  ConfigurationStore::from_home(home)
    .add_installation(&name, home.join(&name))
    .unwrap();
}

#[test]
fn worker_for_wait_failure_test() {
  let Some(home) = std::env::var_os("CHILLMELON_TEST_WAIT_HOME") else {
    return;
  };
  if std::env::var_os("CHILLMELON_TEST_WAIT_FAIL").is_some() {
    panic!("deliberate worker failure");
  }
  fs::write(Path::new(&home).join("worker-finished"), "finished").unwrap();
}

#[test]
fn waits_for_remaining_workers_after_a_failure() {
  let home = tempdir().unwrap();
  let worker = || {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
      .args(["--exact", "worker_for_wait_failure_test"])
      .env("CHILLMELON_TEST_WAIT_HOME", home.path());
    command
  };
  let mut children = vec![
    worker()
      .env("CHILLMELON_TEST_WAIT_FAIL", "1")
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .spawn()
      .unwrap(),
    worker().spawn().unwrap(),
  ];
  let results = wait_for_workers(&mut children);
  assert_eq!(results.len(), 2);
  assert!(!results[0].as_ref().unwrap().success());
  assert!(results[1].as_ref().unwrap().success());
  assert!(home.path().join("worker-finished").exists());
}

fn wait_for_workers(children: &mut [Child]) -> Vec<std::io::Result<ExitStatus>> {
  children.iter_mut().map(Child::wait).collect()
}

#[test]
fn concurrent_processes_do_not_lose_additions() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  for index in 0..6 {
    game(&home.path().join(format!("game-{index}")));
  }
  let executable = std::env::current_exe().unwrap();
  let mut children = Vec::new();
  let mut spawn_error = None;
  for index in 0..6 {
    match Command::new(&executable)
      .args(["--exact", "worker_add_installation"])
      .env("CHILLMELON_TEST_HOME", home.path())
      .env("CHILLMELON_TEST_NAME", format!("game-{index}"))
      .spawn()
    {
      Ok(child) => children.push(child),
      Err(error) => {
        spawn_error = Some(error);
        break;
      }
    }
  }
  let results = wait_for_workers(&mut children);
  assert!(
    spawn_error.is_none(),
    "failed to spawn worker: {spawn_error:?}"
  );
  for result in results {
    assert!(result.unwrap().success());
  }
  let config = store.load().unwrap();
  assert_eq!(config.installations().len(), 6);
  for index in 0..6 {
    assert!(
      config
        .installations()
        .iter()
        .any(|item| item.name() == format!("game-{index}"))
    );
  }
}

#[test]
fn worker_hold_configuration_lock() {
  let Some(home) = std::env::var_os("CHILLMELON_TEST_HOLD_HOME") else {
    return;
  };
  let lock = OpenOptions::new()
    .read(true)
    .write(true)
    .open(Path::new(&home).join(".chillmelon/config.lock"))
    .unwrap();
  lock.lock().unwrap();
  println!("lock-held");
  std::io::stdout().flush().unwrap();
  std::thread::sleep(Duration::from_secs(30));
}

#[test]
fn waiting_writer_can_continue_after_lock_holder_is_terminated() {
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  game(&home.path().join("game"));
  let mut holder = Command::new(std::env::current_exe().unwrap())
    .args(["--exact", "worker_hold_configuration_lock", "--nocapture"])
    .env("CHILLMELON_TEST_HOLD_HOME", home.path())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let mut output = BufReader::new(holder.stdout.take().unwrap());
  let mut line = String::new();
  loop {
    line.clear();
    assert_ne!(
      output.read_line(&mut line).unwrap(),
      0,
      "lock holder exited early"
    );
    if line.contains("lock-held") {
      break;
    }
  }
  let mut writer = Command::new(std::env::current_exe().unwrap())
    .args(["--exact", "worker_add_installation"])
    .env("CHILLMELON_TEST_HOME", home.path())
    .env("CHILLMELON_TEST_NAME", "game")
    .spawn()
    .unwrap();
  std::thread::sleep(Duration::from_millis(300));
  let writer_status = writer.try_wait().unwrap();
  holder.kill().unwrap();
  holder.wait().unwrap();
  let status = match writer_status {
    Some(status) => status,
    None => writer.wait().unwrap(),
  };
  assert!(writer_status.is_none(), "writer did not wait for the lock");
  assert!(status.success());
  assert_eq!(store.load().unwrap().installations().len(), 1);
}

#[test]
fn theme_survives_installation_edits_and_protects_invalid_settings() {
  use chillmelon_core::ThemeChoice;
  let home = tempdir().unwrap();
  let store = ConfigurationStore::from_home(home.path());
  let path = home.path().join(".chillmelon/config.yaml");
  assert!(store.set_theme(ThemeChoice::Dark).is_err());
  assert!(!path.exists());
  store.setup().unwrap();
  assert_eq!(store.snapshot().unwrap().theme(), ThemeChoice::System);
  let game_path = home.path().join("game");
  game(&game_path);
  store.set_theme(ThemeChoice::Light).unwrap();
  let id = store.add_installation("Game", &game_path).unwrap();
  store.select_installation(id).unwrap();
  assert_eq!(store.load().unwrap().theme(), ThemeChoice::Light);
  for choice in [ThemeChoice::Dark, ThemeChoice::System] {
    store.set_theme(choice).unwrap();
    let config = store.snapshot().unwrap();
    assert_eq!(config.theme(), choice);
    assert_eq!(config.selected_installation(), Some(id));
  }
  let bad = "version: 1\ninstallations: []\ntheme: invalid\n";
  private::write_config(&path, bad).unwrap();
  assert!(store.set_theme(ThemeChoice::Light).is_err());
  assert_eq!(fs::read_to_string(path).unwrap(), bad);
}
