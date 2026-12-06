use std::fs;
use std::io;
use std::process::{Command, Stdio};

use chillmelon_core::{
  ConfigurationStore, ConfirmDatabaseInitialisation, OperationStore, OperationStoreError,
};
use rusqlite::Connection;
use tempfile::tempdir;

#[test]
fn missing_store_never_creates_anything_implicitly() {
  let home = tempdir().unwrap();
  let store = OperationStore::from_home(home.path());
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::Missing { .. })
  ));
  assert!(!home.path().join(".chillmelon").exists());
  assert!(store.initialise(ConfirmDatabaseInitialisation).is_err());
  assert!(!home.path().join(".chillmelon").exists());
}

#[test]
fn explicit_initialisation_requires_configuration_and_never_replaces_database() {
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let store = OperationStore::from_home(home.path());
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::Missing { .. })
  ));
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  store.validate().unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  let original = fs::read(&path).unwrap();
  assert!(store.initialise(ConfirmDatabaseInitialisation).is_err());
  assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn unrecognised_and_newer_databases_are_reported_without_replacement() {
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let store = OperationStore::from_home(home.path());
  let path = home.path().join(".chillmelon/operations.sqlite3");
  fs::write(&path, b"not a database").unwrap();
  assert!(store.validate().is_err());
  assert!(store.initialise(ConfirmDatabaseInitialisation).is_err());
  assert_eq!(fs::read(&path).unwrap(), b"not a database");
  fs::remove_file(&path).unwrap();
  drop(Connection::open(&path).unwrap());
  let original = fs::read(&path).unwrap();
  assert!(store.validate().is_err());
  assert_eq!(fs::read(&path).unwrap(), original);
  fs::remove_file(&path).unwrap();
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let db = Connection::open(&path).unwrap();
  db.pragma_update(None, "user_version", 99).unwrap();
  drop(db);
  let original = fs::read(&path).unwrap();
  let error = store.validate().unwrap_err();
  assert!(error.to_string().contains("99"), "{error}");
  assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn malformed_configuration_prevents_database_initialisation() {
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  fs::write(home.path().join(".chillmelon/config.yaml"), "version: [\n").unwrap();
  let store = OperationStore::from_home(home.path());
  assert!(matches!(
    store.initialise(ConfirmDatabaseInitialisation),
    Err(OperationStoreError::Configuration(_))
  ));
  assert!(!home.path().join(".chillmelon/operations.sqlite3").exists());
}

#[cfg(unix)]
#[test]
fn initial_database_is_not_accessible_to_other_users() {
  use std::os::unix::fs::PermissionsExt;
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  OperationStore::from_home(home.path())
    .initialise(ConfirmDatabaseInitialisation)
    .unwrap();
  let mode = fs::metadata(home.path().join(".chillmelon/operations.sqlite3"))
    .unwrap()
    .permissions()
    .mode();
  assert_eq!(mode & 0o077, 0);
}

#[cfg(target_os = "linux")]
#[test]
fn initialisation_refuses_a_directory_accessible_to_other_users() {
  use std::os::unix::fs::PermissionsExt;

  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let directory = home.path().join(".chillmelon");
  let config = fs::read(directory.join("config.yaml")).unwrap();
  for mode in [0o750, 0o701, 0o777, 0o500] {
    fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).unwrap();
    let error = OperationStore::from_home(home.path())
      .initialise(ConfirmDatabaseInitialisation)
      .unwrap_err();
    assert!(matches!(error, OperationStoreError::InsecureStorage { .. }));
    assert_eq!(fs::read(directory.join("config.yaml")).unwrap(), config);
    assert!(!directory.join("operations.sqlite3").exists());
  }
  fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
  OperationStore::from_home(home.path())
    .initialise(ConfirmDatabaseInitialisation)
    .unwrap();
  let database = directory.join("operations.sqlite3");
  let original = fs::read(&database).unwrap();
  fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
  assert!(matches!(
    OperationStore::from_home(home.path()).initialise(ConfirmDatabaseInitialisation),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert!(matches!(
    OperationStore::from_home(home.path()).validate(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert_eq!(fs::read(database).unwrap(), original);
}

#[cfg(target_os = "linux")]
#[test]
fn initialisation_refuses_a_symlinked_application_directory() {
  use std::os::unix::fs::symlink;

  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let directory = home.path().join(".chillmelon");
  let moved = home.path().join("moved");
  fs::rename(&directory, &moved).unwrap();
  symlink(&moved, &directory).unwrap();
  let error = OperationStore::from_home(home.path())
    .initialise(ConfirmDatabaseInitialisation)
    .unwrap_err();
  assert!(matches!(error, OperationStoreError::InsecureStorage { .. }));
  assert!(!moved.join("operations.sqlite3").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn storage_refuses_an_ancestor_writable_by_other_users() {
  use std::os::unix::fs::PermissionsExt;

  let parent = tempdir().unwrap();
  let home = parent.path().join("home");
  fs::create_dir(&home).unwrap();
  ConfigurationStore::from_home(&home).setup().unwrap();
  let store = OperationStore::from_home(&home);
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let database = home.join(".chillmelon/operations.sqlite3");
  let original = fs::read(&database).unwrap();

  fs::set_permissions(parent.path(), fs::Permissions::from_mode(0o777)).unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert!(matches!(
    store.initialise(ConfirmDatabaseInitialisation),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert_eq!(fs::read(&database).unwrap(), original);

  fs::set_permissions(parent.path(), fs::Permissions::from_mode(0o1777)).unwrap();
  store.validate().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn storage_refuses_symlinked_home_ancestors() {
  use std::os::unix::fs::symlink;

  let parent = tempdir().unwrap();
  let home = parent.path().join("home");
  fs::create_dir(&home).unwrap();
  ConfigurationStore::from_home(&home).setup().unwrap();
  let store = OperationStore::from_home(&home);
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let alias = parent.path().join("alias");
  symlink(&home, &alias).unwrap();
  let aliased_store = OperationStore::from_home(&alias);
  assert!(matches!(
    aliased_store.validate(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert!(matches!(
    aliased_store.initialise(ConfirmDatabaseInitialisation),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  store.validate().unwrap();
}

#[test]
fn initialisation_preserves_orphaned_sqlite_sidecars() {
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let directory = home.path().join(".chillmelon");
  let store = OperationStore::from_home(home.path());
  for suffix in ["-journal", "-wal", "-shm"] {
    let sidecar = directory.join(format!("operations.sqlite3{suffix}"));
    fs::write(&sidecar, b"preserve").unwrap();
    assert!(matches!(
      store.initialise(ConfirmDatabaseInitialisation),
      Err(OperationStoreError::SidecarPresent { .. })
    ));
    assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
    assert!(!directory.join("operations.sqlite3").exists());
    fs::remove_file(sidecar).unwrap();
  }
}

#[cfg(target_os = "linux")]
#[test]
fn validation_refuses_unprotected_or_linked_database_and_sidecars() {
  use std::os::unix::fs::{PermissionsExt, symlink};

  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let directory = home.path().join(".chillmelon");
  let database = directory.join("operations.sqlite3");
  fs::set_permissions(&database, fs::Permissions::from_mode(0o644)).unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  fs::set_permissions(&database, fs::Permissions::from_mode(0o600)).unwrap();

  let original = directory.join("original.sqlite3");
  fs::rename(&database, &original).unwrap();
  symlink(&original, &database).unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  fs::remove_file(&database).unwrap();
  fs::hard_link(&original, &database).unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  fs::remove_file(&database).unwrap();
  fs::rename(&original, &database).unwrap();

  let linked_file = directory.join("linked-file");
  fs::write(&linked_file, b"preserve").unwrap();
  fs::set_permissions(&linked_file, fs::Permissions::from_mode(0o600)).unwrap();
  for suffix in ["-journal", "-wal", "-shm"] {
    let sidecar = directory.join(format!("operations.sqlite3{suffix}"));
    fs::write(&sidecar, b"preserve").unwrap();
    fs::set_permissions(&sidecar, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(
      store.validate(),
      Err(OperationStoreError::InsecureStorage { .. })
    ));
    assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
    fs::remove_file(&sidecar).unwrap();
    symlink(&database, &sidecar).unwrap();
    assert!(matches!(
      store.validate(),
      Err(OperationStoreError::InsecureStorage { .. })
    ));
    fs::remove_file(&sidecar).unwrap();
    fs::hard_link(&linked_file, &sidecar).unwrap();
    assert!(matches!(
      store.validate(),
      Err(OperationStoreError::InsecureStorage { path, .. }) if path == sidecar
    ));
    fs::remove_file(sidecar).unwrap();
  }
  store.validate().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn validation_accepts_protected_active_wal_sidecars() {
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let database = home.path().join(".chillmelon/operations.sqlite3");
  let db = Connection::open(database).unwrap();
  db.pragma_update(None, "journal_mode", "WAL").unwrap();
  db.execute_batch("BEGIN IMMEDIATE; UPDATE storage_identity SET name = name;")
    .unwrap();
  store.validate().unwrap();
  db.execute_batch("ROLLBACK;").unwrap();
}

#[test]
fn concurrent_initialisation_has_exactly_one_winner() {
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let mut threads = Vec::new();
  for _ in 0..4 {
    let home = home.path().to_path_buf();
    threads.push(std::thread::spawn(move || {
      OperationStore::from_home(home).initialise(ConfirmDatabaseInitialisation)
    }));
  }

  let succeeded = threads
    .into_iter()
    .map(|thread| thread.join().unwrap())
    .filter(Result::is_ok)
    .count();
  assert_eq!(succeeded, 1);
  OperationStore::from_home(home.path()).validate().unwrap();
}

#[test]
fn worker_initialise_database() {
  let Some(home) = std::env::var_os("CHILLMELON_TEST_DATABASE_HOME") else {
    return;
  };
  match OperationStore::from_home(home).initialise(ConfirmDatabaseInitialisation) {
    Ok(()) => println!("created"),
    Err(OperationStoreError::Io { source, .. })
      if source.kind() == io::ErrorKind::AlreadyExists =>
    {
      println!("already-exists");
    }
    Err(error) => panic!("unexpected initialisation error: {error}"),
  }
}

#[test]
fn concurrent_process_initialisation_has_exactly_one_winner() {
  let home = tempdir().unwrap();
  ConfigurationStore::from_home(home.path()).setup().unwrap();
  let mut children = Vec::new();
  for _ in 0..4 {
    children.push(
      Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "worker_initialise_database", "--nocapture"])
        .env("CHILLMELON_TEST_DATABASE_HOME", home.path())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap(),
    );
  }
  let mut successes = 0;
  for child in children {
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    if text.contains("created") {
      successes += 1;
    } else {
      assert!(text.contains("already-exists"), "{text}");
    }
  }
  assert_eq!(successes, 1);
  OperationStore::from_home(home.path()).validate().unwrap();
}
