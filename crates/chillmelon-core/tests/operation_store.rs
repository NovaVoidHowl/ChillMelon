#[path = "../../../tests/private.rs"]
pub mod private;

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use chillmelon_core::{
  ConfigurationStore, ConfirmDatabaseInitialisation, OperationStore, OperationStoreError,
};
use private::tempdir;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

const WRITTEN_IDENTITY: &str = "synthetic identity written by crash fixture";
const WRITER_READY: &str = "operation-store-crash-writer-ready";

fn setup_home(home: &Path) {
  ConfigurationStore::from_home(home).setup().unwrap();
  #[cfg(windows)]
  OperationStore::from_home(home)
    .protect_directory(chillmelon_core::ConfirmDirectoryPermissionChange)
    .unwrap();
}

#[cfg(windows)]
fn grant_everyone(path: &std::path::Path, rights: &str) {
  let status = Command::new("icacls")
    .arg(path)
    .arg("/grant")
    .arg(format!("*S-1-1-0:{rights}"))
    .status()
    .unwrap();
  assert!(status.success(), "icacls failed: {status}");
}

#[cfg(windows)]
#[test]
fn unsafe_windows_acl_requires_explicit_permission_change() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let directory = home.path().join(".chillmelon");
  let configuration = fs::read(directory.join("config.yaml")).unwrap();
  grant_everyone(&directory, "(OI)(CI)F");
  let store = OperationStore::from_home(home.path());
  assert!(matches!(
    store.initialise(ConfirmDatabaseInitialisation),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert!(!directory.join("operations.sqlite3").exists());
  assert_eq!(
    fs::read(directory.join("config.yaml")).unwrap(),
    configuration
  );

  store
    .protect_directory(chillmelon_core::ConfirmDirectoryPermissionChange)
    .unwrap();
  assert_eq!(
    fs::read(directory.join("config.yaml")).unwrap(),
    configuration
  );
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  store.validate().unwrap();
}

#[cfg(windows)]
#[test]
fn windows_rejects_inheriting_directory_without_changing_existing_database() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let directory = home.path().join(".chillmelon");
  let path = directory.join("operations.sqlite3");
  let original = fs::read(&path).unwrap();
  let status = Command::new("icacls")
    .arg(&directory)
    .arg("/inheritance:e")
    .status()
    .unwrap();
  assert!(status.success(), "icacls failed: {status}");
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert_eq!(fs::read(path).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn windows_validation_rejects_broad_database_and_sidecar_permissions() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  let original = fs::read(&path).unwrap();
  grant_everyone(&path, "R");
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { path: rejected, .. }) if rejected == path
  ));
  assert_eq!(fs::read(&path).unwrap(), original);
  let status = Command::new("icacls")
    .arg(&path)
    .args(["/remove:g", "*S-1-1-0"])
    .status()
    .unwrap();
  assert!(status.success(), "icacls failed: {status}");
  let db = Connection::open(&path).unwrap();
  db.pragma_update(None, "journal_mode", "WAL").unwrap();
  db.execute_batch("BEGIN IMMEDIATE; UPDATE storage_identity SET name = name;")
    .unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::SidecarPresent { .. })
  ));
  for suffix in ["-wal", "-shm"] {
    let sidecar = path.with_file_name(format!("operations.sqlite3{suffix}"));
    grant_everyone(&sidecar, "R");
    assert!(matches!(
      store.validate(),
      Err(OperationStoreError::InsecureStorage { path, .. }) if path == sidecar
    ));
    let status = Command::new("icacls")
      .arg(&sidecar)
      .args(["/remove:g", "*S-1-1-0"])
      .status()
      .unwrap();
    assert!(status.success(), "icacls failed: {status}");
  }
  db.execute_batch("ROLLBACK;").unwrap();
}

#[cfg(windows)]
#[test]
fn windows_validation_rejects_hard_linked_database() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  fs::hard_link(&path, home.path().join("another-link")).unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { path: rejected, .. }) if rejected == path
  ));
}

#[cfg(windows)]
#[test]
fn windows_validation_rejects_broad_rollback_journal_permissions() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  let db = Connection::open(&path).unwrap();
  db.execute_batch("BEGIN IMMEDIATE; UPDATE storage_identity SET name = 'temporary';")
    .unwrap();
  let journal = path.with_file_name("operations.sqlite3-journal");
  assert!(journal.exists());
  grant_everyone(&journal, "R");
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::InsecureStorage { path, .. }) if path == journal
  ));
  db.execute_batch("ROLLBACK;").unwrap();
  store.validate().unwrap();
}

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
  setup_home(home.path());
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
  setup_home(home.path());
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
fn writable_check_rejects_unrecognised_and_newer_databases() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  let path = home.path().join(".chillmelon/operations.sqlite3");
  assert!(matches!(
    store.check_writable(),
    Err(OperationStoreError::Missing { .. })
  ));
  fs::write(&path, b"not a database").unwrap();
  let original = fs::read(&path).unwrap();
  assert!(store.check_writable().is_err());
  assert_eq!(fs::read(&path).unwrap(), original);
  fs::remove_file(&path).unwrap();
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let db = Connection::open(&path).unwrap();
  db.pragma_update(None, "user_version", 99).unwrap();
  drop(db);
  let original = fs::read(&path).unwrap();
  assert!(store.check_writable().is_err());
  assert_eq!(fs::read(&path).unwrap(), original);
  let db = Connection::open(&path).unwrap();
  db.pragma_update(None, "user_version", 1).unwrap();
  db.pragma_update(None, "application_id", 0).unwrap();
  drop(db);
  let original = fs::read(&path).unwrap();
  assert!(matches!(
    store.check_writable(),
    Err(OperationStoreError::Invalid { .. })
  ));
  assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn writable_check_preserves_existing_sidecars_and_refuses_wal_mode() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  store.check_writable().unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  let original = fs::read(&path).unwrap();
  for suffix in ["-journal", "-wal", "-shm"] {
    let sidecar = path.with_file_name(format!("operations.sqlite3{suffix}"));
    fs::write(&sidecar, b"preserve").unwrap();
    assert!(matches!(
      store.check_writable(),
      Err(OperationStoreError::SidecarPresent { path }) if path == sidecar
    ));
    assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::remove_file(sidecar).unwrap();
  }
  let db = Connection::open(&path).unwrap();
  let mode: String = db
    .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))
    .unwrap();
  assert_eq!(mode.to_ascii_lowercase(), "wal");
  drop(db);
  let original = fs::read(&path).unwrap();
  assert!(store.check_writable().is_err());
  assert_eq!(fs::read(&path).unwrap(), original);
  for suffix in ["-journal", "-wal", "-shm"] {
    assert!(
      !path
        .with_file_name(format!("operations.sqlite3{suffix}"))
        .exists()
    );
  }
}

#[test]
fn validation_preserves_existing_sidecars_and_refuses_wal_mode() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  let original = fs::read(&path).unwrap();
  for suffix in ["-journal", "-wal", "-shm"] {
    let sidecar = path.with_file_name(format!("operations.sqlite3{suffix}"));
    fs::write(&sidecar, b"preserve").unwrap();
    #[cfg(target_os = "linux")]
    {
      use std::os::unix::fs::PermissionsExt;
      fs::set_permissions(&sidecar, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(matches!(
      store.validate(),
      Err(OperationStoreError::SidecarPresent { path }) if path == sidecar
    ));
    assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::remove_file(sidecar).unwrap();
  }
  store.validate().unwrap();
  let db = Connection::open(&path).unwrap();
  let mode: String = db
    .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))
    .unwrap();
  assert_eq!(mode.to_ascii_lowercase(), "wal");
  drop(db);
  let wal_database = fs::read(&path).unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::Invalid { .. })
  ));
  assert_eq!(fs::read(&path).unwrap(), wal_database);
  for suffix in ["-journal", "-wal", "-shm"] {
    assert!(
      !path
        .with_file_name(format!("operations.sqlite3{suffix}"))
        .exists()
    );
  }
}

#[test]
fn writable_check_preserves_hot_journal_and_sqlite_recovers_a_copy() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  let journal = path.with_file_name("operations.sqlite3-journal");
  let committed_database = fs::read(&path).unwrap();
  let previous_identity = {
    let database = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    read_storage_identity(&database)
  };

  kill_storage_writer(&path, false, WRITTEN_IDENTITY);

  let interrupted_database = fs::read(&path).unwrap();
  assert!(
    interrupted_database != committed_database
      && interrupted_database
        .windows(WRITTEN_IDENTITY.len())
        .any(|bytes| bytes == WRITTEN_IDENTITY.as_bytes()),
    "the uncommitted identity must have reached the main database file"
  );
  let hot_journal = fs::read(&journal).unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::SidecarPresent { path }) if path == journal
  ));
  assert_eq!(fs::read(&path).unwrap(), interrupted_database);
  assert_eq!(fs::read(&journal).unwrap(), hot_journal);
  assert!(matches!(
    store.check_writable(),
    Err(OperationStoreError::SidecarPresent { path }) if path == journal
  ));
  assert!(
    fs::read(&path).unwrap() == interrupted_database,
    "the writable check changed the main database"
  );
  assert!(
    fs::read(&journal).unwrap() == hot_journal,
    "the writable check changed the hot journal"
  );

  let recovery = tempdir().unwrap();
  let copy = recovery.path().join("operations.sqlite3");
  let copy_journal = recovery.path().join("operations.sqlite3-journal");
  fs::write(&copy, &interrupted_database).unwrap();
  fs::write(&copy_journal, &hot_journal).unwrap();
  let database = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
  assert_eq!(read_storage_identity(&database), previous_identity);
  database.close().unwrap();
  assert!(!copy_journal.try_exists().unwrap());
}

#[test]
fn sqlite_retains_committed_identity_after_writer_termination() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");

  kill_storage_writer(&path, true, WRITTEN_IDENTITY);

  assert!(
    !path
      .with_file_name("operations.sqlite3-journal")
      .try_exists()
      .unwrap()
  );
  let database = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
  assert_eq!(read_storage_identity(&database), WRITTEN_IDENTITY);
}

#[test]
fn repeated_preflight_preserves_both_unacknowledged_writer_outcomes() {
  for committed in [false, true] {
    let home = tempdir().unwrap();
    setup_home(home.path());
    OperationStore::from_home(home.path())
      .initialise(ConfirmDatabaseInitialisation)
      .unwrap();
    let path = home.path().join(".chillmelon/operations.sqlite3");
    let journal = path.with_file_name("operations.sqlite3-journal");
    kill_storage_writer(&path, committed, WRITTEN_IDENTITY);
    let bytes = fs::read(&path).unwrap();
    assert!(
      bytes
        .windows(WRITTEN_IDENTITY.len())
        .any(|w| w == WRITTEN_IDENTITY.as_bytes())
    );
    let hot = (!committed).then(|| fs::read(&journal).unwrap());

    for _ in 0..2 {
      let store = OperationStore::from_home(home.path());
      for check in [OperationStore::validate, OperationStore::check_writable] {
        let error = check(&store).unwrap_err();
        if let Some(expected) = &hot {
          assert!(matches!(error, OperationStoreError::SidecarPresent { path } if path == journal));
          assert_eq!(&fs::read(&journal).unwrap(), expected);
        } else {
          // The control deliberately commits a foreign identity. Never repair it.
          assert!(matches!(error, OperationStoreError::Invalid { .. }));
          assert!(!journal.try_exists().unwrap());
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
      }
    }
  }
}

#[test]
fn compare_paired_and_swapped_hot_journals() {
  let fixtures =
    [("committed A", "pending A"), ("committed B", "pending B")].map(|(expected, pending)| {
      let home = tempdir().unwrap();
      setup_home(home.path());
      let store = OperationStore::from_home(home.path());
      store.initialise(ConfirmDatabaseInitialisation).unwrap();
      let path = home.path().join(".chillmelon/operations.sqlite3");
      let journal = path.with_file_name("operations.sqlite3-journal");
      let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
      assert_eq!(
        db.execute("UPDATE storage_identity SET name = ?1", [expected])
          .unwrap(),
        1
      );
      assert_eq!(read_storage_identity(&db), expected);
      db.close().unwrap();

      let contains_pending = |bytes: &[u8]| {
        bytes
          .windows(pending.len())
          .any(|w| w == pending.as_bytes())
      };
      assert!(!contains_pending(&fs::read(&path).unwrap()));
      kill_storage_writer(&path, false, pending);
      let main = fs::read(path).unwrap();
      assert!(contains_pending(&main), "{pending} did not spill");
      let hot = fs::read(journal).unwrap();
      assert!(hot.starts_with(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]));
      (home, expected, main, hot)
    });

  for (source, expected, main, _) in &fixtures {
    for (donor, journal_value, _, hot) in &fixtures {
      // Keep both crash sets intact. Only the swapped pairs need new source homes.
      let paired = expected == journal_value;
      let swapped;
      let home = if paired {
        source.path()
      } else {
        swapped = tempdir().unwrap();
        setup_home(swapped.path());
        for (from, name) in [
          (source, "operations.sqlite3"),
          (donor, "operations.sqlite3-journal"),
        ] {
          let file = Path::new(".chillmelon").join(name);
          fs::copy(from.path().join(&file), swapped.path().join(file)).unwrap();
        }
        swapped.path()
      };
      let store = OperationStore::from_home(home);
      let path = home.join(".chillmelon/operations.sqlite3");
      let journal = path.with_file_name("operations.sqlite3-journal");
      let unchanged = || {
        assert!(fs::read(&path).unwrap() == *main, "source database changed");
        assert!(
          fs::read(&journal).unwrap() == *hot,
          "source journal changed"
        );
      };
      unchanged();
      for check in [OperationStore::validate, OperationStore::check_writable] {
        let result = check(&store);
        unchanged();
        assert!(
          matches!(result, Err(OperationStoreError::SidecarPresent { path }) if path == journal)
        );
      }

      println!("database={expected}, journal={journal_value}");
      observe_journal_copy(main, hot, expected, paired);
      unchanged();
      println!("both checks refused, source unchanged");
    }
  }
}

#[test]
fn observe_stale_journal_after_a_newer_commit() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let path = home.path().join(".chillmelon/operations.sqlite3");
  let journal = path.with_file_name("operations.sqlite3-journal");
  let previous_identity = {
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    read_storage_identity(&db)
  };

  let pending = "older interrupted write";
  kill_storage_writer(&path, false, pending);
  let interrupted = fs::read(&path).unwrap();
  assert!(
    interrupted
      .windows(pending.len())
      .any(|bytes| bytes == pending.as_bytes())
  );
  let stale_journal = fs::read(&journal).unwrap();
  assert!(stale_journal.starts_with(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]));
  observe_journal_copy(&interrupted, &stale_journal, &previous_identity, true);

  {
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    assert_eq!(read_storage_identity(&db), previous_identity);
    assert_eq!(
      db.execute(
        "UPDATE storage_identity SET name = ?1 WHERE id = 1",
        ["newer committed write"],
      )
      .unwrap(),
      1
    );
    db.close().unwrap();
  }
  assert!(!journal.try_exists().unwrap());
  {
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(read_storage_identity(&db), "newer committed write");
    db.close().unwrap();
  }
  let newer_database = fs::read(&path).unwrap();
  fs::write(&journal, &stale_journal).unwrap();
  #[cfg(target_os = "linux")]
  {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&journal, fs::Permissions::from_mode(0o600)).unwrap();
  }
  for check in [OperationStore::validate, OperationStore::check_writable] {
    assert!(matches!(
      check(&store),
      Err(OperationStoreError::SidecarPresent { path }) if path == journal
    ));
    assert_eq!(fs::read(&path).unwrap(), newer_database);
    assert_eq!(fs::read(&journal).unwrap(), stale_journal);
  }
  println!("database=newer committed write, journal=older interrupted write");
  observe_journal_copy(
    &newer_database,
    &stale_journal,
    "newer committed write",
    false,
  );
  assert_eq!(fs::read(&path).unwrap(), newer_database);
  assert_eq!(fs::read(&journal).unwrap(), stale_journal);
}

fn observe_journal_copy(main: &[u8], hot: &[u8], expected: &str, paired: bool) {
  let recovery = tempdir().unwrap();
  let copy = recovery.path().join("operations.sqlite3");
  let sidecar = recovery.path().join("operations.sqlite3-journal");
  fs::write(&copy, main).unwrap();
  fs::write(&sidecar, hot).unwrap();
  // Opening can succeed before the first read triggers playback. Neither
  // successful playback nor structural integrity establishes provenance.
  match Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_WRITE) {
    Err(error) => {
      println!("open failed: {error:?}, read/integrity skipped");
      assert!(!paired);
    }
    Ok(db) => {
      let value = db.query_row(
        "SELECT name FROM storage_identity WHERE id = 1",
        [],
        |row| row.get::<_, String>(0),
      );
      let matches = value.as_deref().ok() == Some(expected);
      let integrity = db
        .prepare("PRAGMA integrity_check")
        .and_then(|mut statement| {
          statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()
        });
      let close = db.close().map_err(|(_, error)| error);
      println!(
        "open ok, read={value:?}, matches={matches}, integrity={integrity:?}, close={close:?}"
      );
      if paired {
        assert_eq!(value.unwrap(), expected);
        assert_eq!(integrity.unwrap(), ["ok"]);
        close.unwrap();
      }
    }
  }
  let remains = sidecar.try_exists().unwrap();
  println!("journal remains={remains}");
  if paired {
    assert!(!remains);
  }
}

fn read_storage_identity(database: &Connection) -> String {
  database
    .query_row(
      "SELECT name FROM storage_identity WHERE id = 1",
      [],
      |row| row.get(0),
    )
    .unwrap()
}

#[test]
#[ignore = "run in a child process by the writer-termination tests"]
fn worker_writes_before_termination() {
  let Some(path) = std::env::var_os("CHILLMELON_TEST_CRASH_DATABASE") else {
    return;
  };
  let commit_before_kill: bool = std::env::var("CHILLMELON_TEST_COMMIT_BEFORE_KILL")
    .unwrap()
    .parse()
    .unwrap();
  let mut database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
  let mode: String = database
    .pragma_update_and_check(None, "journal_mode", "DELETE", |row| row.get(0))
    .unwrap();
  assert_eq!(mode, "delete");
  database.pragma_update(None, "synchronous", "FULL").unwrap();
  let transaction = database
    .transaction_with_behavior(TransactionBehavior::Immediate)
    .unwrap();
  transaction
    .execute(
      "UPDATE storage_identity SET name = ?1 WHERE id = 1",
      [std::env::var("CHILLMELON_TEST_WRITTEN_IDENTITY").unwrap()],
    )
    .unwrap();
  // Flush a dirty page while the transaction is still open, without relying on cache pressure.
  transaction.cache_flush().unwrap();
  if commit_before_kill {
    transaction.commit().unwrap();
  }
  println!("{WRITER_READY}");
  io::stdout().flush().unwrap();
  // Keep the connection, and any uncommitted transaction, alive until forced termination.
  io::stdin().read_line(&mut String::new()).unwrap();
  panic!("the parent should terminate the writer before it leaves the barrier");
}

fn kill_storage_writer(path: &Path, commit_before_kill: bool, identity: &str) {
  let mut child = Command::new(std::env::current_exe().unwrap())
    .args([
      "--exact",
      "worker_writes_before_termination",
      "--ignored",
      "--nocapture",
    ])
    .env("CHILLMELON_TEST_CRASH_DATABASE", path)
    .env("CHILLMELON_TEST_WRITTEN_IDENTITY", identity)
    .env(
      "CHILLMELON_TEST_COMMIT_BEFORE_KILL",
      commit_before_kill.to_string(),
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let stdin = child.stdin.take().unwrap();
  let stdout = child.stdout.take().unwrap();
  let (ready_sender, ready_receiver) = mpsc::channel();
  let reader = std::thread::spawn(move || {
    for line in BufReader::new(stdout).lines() {
      if line.unwrap().ends_with(WRITER_READY) {
        ready_sender.send(()).unwrap();
        break;
      }
    }
  });
  let ready = ready_receiver.recv_timeout(Duration::from_secs(10));
  let killed = child.kill();
  if killed.is_err() {
    drop(stdin);
  }
  let status = child.wait().unwrap();
  reader.join().unwrap();
  ready.expect("SQLite writer did not reach the termination barrier");
  killed.expect("cannot terminate the SQLite writer");
  assert!(
    !status.success(),
    "writer should exit by forced termination"
  );
}

#[cfg(target_os = "linux")]
#[test]
fn writable_check_rejects_an_unsafe_storage_lock() {
  use std::os::unix::fs::{PermissionsExt, symlink};

  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let directory = home.path().join(".chillmelon");
  let lock = directory.join("operations.lock");
  let database = directory.join("operations.sqlite3");
  let original = fs::read(&database).unwrap();
  fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).unwrap();
  assert!(matches!(
    store.check_writable(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  fs::remove_file(&lock).unwrap();
  let target = directory.join("lock-target");
  fs::write(&target, b"preserve").unwrap();
  symlink(&target, &lock).unwrap();
  assert!(store.check_writable().is_err());
  assert_eq!(fs::read(&target).unwrap(), b"preserve");
  fs::remove_file(&lock).unwrap();
  fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
  fs::hard_link(&target, &lock).unwrap();
  assert!(matches!(
    store.check_writable(),
    Err(OperationStoreError::InsecureStorage { .. })
  ));
  assert_eq!(fs::read(&target).unwrap(), b"preserve");
  assert_eq!(fs::read(&database).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn writable_check_rejects_a_broad_storage_lock_acl() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let lock = home.path().join(".chillmelon/operations.lock");
  let database = home.path().join(".chillmelon/operations.sqlite3");
  let original = fs::read(&database).unwrap();
  grant_everyone(&lock, "R");
  assert!(matches!(
    store.check_writable(),
    Err(OperationStoreError::InsecureStorage { path, .. }) if path == lock
  ));
  assert_eq!(fs::read(database).unwrap(), original);
}

#[test]
fn malformed_configuration_prevents_database_initialisation() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  private::write_config(home.path().join(".chillmelon/config.yaml"), "version: [\n").unwrap();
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
  setup_home(home.path());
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
  setup_home(home.path());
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
  setup_home(home.path());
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
  private::create_dir_all(&home).unwrap();
  setup_home(&home);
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
  private::create_dir_all(&home).unwrap();
  setup_home(&home);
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
  setup_home(home.path());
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
  setup_home(home.path());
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

#[test]
fn validation_refuses_protected_active_wal_sidecars() {
  let home = tempdir().unwrap();
  setup_home(home.path());
  let store = OperationStore::from_home(home.path());
  store.initialise(ConfirmDatabaseInitialisation).unwrap();
  let database = home.path().join(".chillmelon/operations.sqlite3");
  let db = Connection::open(&database).unwrap();
  db.pragma_update(None, "journal_mode", "WAL").unwrap();
  db.execute_batch("BEGIN IMMEDIATE; UPDATE storage_identity SET name = name;")
    .unwrap();
  assert!(matches!(
    store.validate(),
    Err(OperationStoreError::SidecarPresent { .. })
  ));
  db.execute_batch("ROLLBACK;").unwrap();
}

#[test]
fn concurrent_initialisation_has_exactly_one_winner() {
  let home = tempdir().unwrap();
  setup_home(home.path());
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
  setup_home(home.path());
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

// Keep the private fixture on failure so unexpected files remain available for inspection.
fn experiment(run: impl FnOnce(&Path)) {
  let home = tempdir().unwrap().keep();
  eprintln!("synthetic fixture: {}", home.display());
  run(&home);
  for directory in [home.clone(), home.join(".chillmelon")] {
    if directory.try_exists().unwrap() {
      for entry in fs::read_dir(directory).unwrap() {
        let name = entry.unwrap().file_name();
        let name = name.to_str().unwrap();
        assert!(!name.ends_with("-journal") && !name.ends_with("-wal") && !name.ends_with("-shm"));
      }
    }
  }
  fs::remove_dir_all(home).unwrap();
}

fn check_profile(db: &Connection, level: i32) {
  let mode: String = db
    .pragma_query_value(None, "journal_mode", |r| r.get(0))
    .unwrap();
  let sync: i32 = db
    .pragma_query_value(None, "synchronous", |r| r.get(0))
    .unwrap();
  assert_eq!((mode.as_str(), sync), ("delete", level));
}

#[test]
fn qualification_delete_sync_is_connection_local() {
  experiment(|home| {
    let path = home.join("probe.db");
    let full = Connection::open(&path).unwrap();
    full
      .execute_batch(
        "PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; CREATE TABLE probe(id INTEGER);",
      )
      .unwrap();
    let extra = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    extra
      .execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=EXTRA;")
      .unwrap();
    check_profile(&extra, 3);
    check_profile(&full, 2);
    extra.close().unwrap();
    full.close().unwrap();
    eprintln!("SQLite {}", rusqlite::version());
  });
}

fn observed_step(path: &Path) -> i64 {
  let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
  let integrity: String = db
    .pragma_query_value(None, "integrity_check", |r| r.get(0))
    .unwrap();
  assert_eq!(integrity, "ok");
  let count = db
    .query_row(
      "SELECT count(*) FROM steps WHERE operation = 7 AND step = 1",
      [],
      |r| r.get(0),
    )
    .unwrap();
  db.close().unwrap();
  count
}

const STEPS: &str =
  "CREATE TABLE steps(operation INTEGER, step INTEGER, PRIMARY KEY(operation, step))";
const RECORD: &str = "INSERT INTO steps VALUES (7, 1)";

#[test]
fn qualification_lost_reply_requires_fresh_observation() {
  fn read_after_disconnect(
    path: &Path,
    request: mpsc::Sender<mpsc::Sender<()>>,
    writer: std::thread::JoinHandle<usize>,
  ) -> bool {
    let (reply, response) = mpsc::channel();
    request.send(reply).unwrap();
    assert_eq!(response.recv(), Err(mpsc::RecvError));
    drop(request);
    // A panic also disconnects the channel. Check the writer before interpreting the database.
    assert_eq!(writer.join().expect("writer failed"), 1);
    match observed_step(path) {
      0 => false,
      1 => true,
      count => panic!("unexpected step count: {count}"),
    }
  }

  for committed in [false, true] {
    experiment(|home| {
      let path = home.join("probe.db");
      let writer_path = path.clone();
      let (request, requests) = mpsc::channel::<mpsc::Sender<()>>();
      let writer = std::thread::spawn(move || {
        let mut db = Connection::open(writer_path).unwrap();
        db.execute_batch(STEPS).unwrap();
        let mut attempts = 0;
        for reply in requests {
          let tx = db.transaction().unwrap();
          attempts += 1;
          tx.execute(RECORD, []).unwrap();
          if committed {
            tx.commit().unwrap();
          } else {
            tx.rollback().unwrap();
          }
          drop(reply);
        }
        db.close().unwrap();
        attempts
      });

      let present = read_after_disconnect(&path, request, writer);
      assert_eq!(present, committed);
      assert_eq!(observed_step(&path), i64::from(present));
    });
  }
}

#[test]
fn qualification_missing_and_restored_history() {
  experiment(|home| {
    setup_home(home);
    let store = OperationStore::from_home(home);
    store.initialise(ConfirmDatabaseInitialisation).unwrap();
    let path = home.join(".chillmelon/operations.sqlite3");
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    db.execute_batch(STEPS).unwrap();
    db.close().unwrap();
    store.validate().unwrap();
    let old = path.with_file_name("old.db");
    fs::copy(&path, &old).unwrap();
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    db.execute(RECORD, []).unwrap();
    db.close().unwrap();
    store.validate().unwrap();
    assert_eq!(observed_step(&path), 1);
    fs::rename(&path, path.with_file_name("new.db")).unwrap();
    for _ in 0..2 {
      let reopened = OperationStore::from_home(home);
      assert!(matches!(
        reopened.validate(),
        Err(OperationStoreError::Missing { .. })
      ));
      assert!(matches!(
        reopened.check_writable(),
        Err(OperationStoreError::Missing { .. })
      ));
      assert!(!path.try_exists().unwrap());
    }
    fs::rename(old, &path).unwrap();
    for _ in 0..2 {
      let reopened = OperationStore::from_home(home);
      reopened.validate().unwrap();
      reopened.check_writable().unwrap();
      assert_eq!(observed_step(&path), 0);
    }
    assert_eq!(observed_step(&path.with_file_name("new.db")), 1);
  });
}

#[test]
fn qualification_sqlite_integrity_misses_older_copy() {
  experiment(|home| {
    let path = home.join("probe.db");
    let old = home.join("old.db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(STEPS).unwrap();
    db.close().unwrap();
    fs::copy(&path, &old).unwrap();
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    db.execute(RECORD, []).unwrap();
    db.close().unwrap();
    let newer = home.join("new.db");
    fs::rename(&path, &newer).unwrap();
    assert!(Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).is_err());
    assert!(!path.try_exists().unwrap());
    fs::rename(old, &path).unwrap();
    for _ in 0..2 {
      assert_eq!(observed_step(&newer), 1);
      assert_eq!(observed_step(&path), 0);
    }
  });
}
