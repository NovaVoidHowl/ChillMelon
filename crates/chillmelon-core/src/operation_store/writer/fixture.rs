use super::*;
#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt;

const RECORD_SCHEMA: &str = "CREATE TABLE operation_record (
          plan INTEGER PRIMARY KEY CHECK(plan > 0),
          operation INTEGER NOT NULL UNIQUE CHECK(operation > 0)
        ) STRICT";

impl Writer {
  pub(super) fn new() -> Result<Self, OperationStoreError> {
    let home = crate::private::tempdir()
      .map_err(|e| io_error("cannot create synthetic home", &std::env::temp_dir(), e))?;
    ConfigurationStore::from_home(home.path())
      .setup()
      .map_err(OperationStoreError::Configuration)?;
    let store = OperationStore::from_home(home.path());
    #[cfg(windows)]
    store.protect_directory(ConfirmDirectoryPermissionChange)?;
    store.initialise(ConfirmDatabaseInitialisation)?;
    let directory = home.path().join(".chillmelon");
    let _lock = StorageLock::acquire(&directory)?;
    let database = directory.join("operations.sqlite3");
    #[cfg(windows)]
    // An attributes-only handle does not participate in Windows sharing checks.
    let database_guard = private_file(&database)?;
    // Only the fresh fixture receives the candidate schema. Never migrate an existing store.
    let mut db = GuardedConnection::open(&database, true)?;
    ensure_sqlite_writable(&db.connection, &database)?;
    configure(&db.connection, &database)?;
    validate_database(&db.connection, &database)?;
    let sql = |e| sqlite_error("cannot initialise synthetic records", &database, e);
    let tx = db.connection.transaction().map_err(sql)?;
    tx.execute_batch(RECORD_SCHEMA).map_err(sql)?;
    // A private journal is expected during the schema transaction.
    check_existing_sidecars(&database)?;
    tx.commit().map_err(sql)?;
    db.close()?;
    let witness = directory.join("operations.witness");
    #[cfg(windows)]
    let file = windows::open_file(&witness, true)?;
    #[cfg(target_os = "linux")]
    let file = fs::OpenOptions::new()
      .create_new(true)
      .read(true)
      .write(true)
      .mode(0o600)
      .open(&witness)
      .map_err(|e| io_error("cannot create witness", &witness, e))?;
    let mut writer = Self {
      home: Some(home),
      directory,
      database,
      witness,
      file,
      #[cfg(windows)]
      database_guard,
      history: None,
    };
    let history = History::checkpoint(writer.snapshot()?);
    writer.publish(&history.complete, false)?;
    writer.history = Some(history);
    Ok(writer)
  }

  pub(super) fn append(
    &mut self,
    plan: i64,
    operation: i64,
    fault: Option<Fault>,
  ) -> Result<SyncScope, OperationStoreError> {
    self.append_observed(plan, operation, fault, |_| {})
  }

  pub(super) fn into_home(self) -> tempfile::TempDir {
    self.home.unwrap()
  }

  // Only a caller that received success can seal a clean session. Never do this on drop.
  pub(super) fn acknowledge(&mut self) -> Result<(), OperationStoreError> {
    let (_lock, history) = self.take_checked_history()?;
    let checkpoint = History::checkpoint(history.database);
    self.publish(&checkpoint.complete, false)?;
    Ok(())
  }

  pub(super) fn reopen(directory: &Path) -> Result<Self, OperationStoreError> {
    Self::open_checkpoint(directory).map_err(|error| {
      invalid(
        directory,
        &format!(
          "{error}. Writes blocked. Keep the database, witness and sidecars together. \
           Seek guided recovery to review the last operation and backups. \
           Do not reset and do not retry."
        ),
      )
    })
  }

  fn open_checkpoint(directory: &Path) -> Result<Self, OperationStoreError> {
    // Reopening must not silently create even a missing lock.
    let lock = directory.join("operations.lock");
    fs::symlink_metadata(&lock).map_err(|e| io_error("cannot inspect storage lock", &lock, e))?;
    let _lock = StorageLock::acquire(directory)?;
    let database = directory.join("operations.sqlite3");
    let witness = directory.join("operations.witness");
    #[cfg(windows)]
    let file = private_file(&witness)?;
    #[cfg(target_os = "linux")]
    let file = linux::open_private(&witness, rustix::fs::OFlags::RDWR)?;
    let mut writer = Self {
      home: None,
      directory: directory.to_owned(),
      #[cfg(windows)]
      database_guard: private_file(&database)?,
      database,
      witness,
      file,
      history: None,
    };
    let history = History::checkpoint(writer.snapshot()?);
    if writer.read_witness()? != history.complete {
      return Err(invalid(
        &writer.witness,
        "missing acknowledgement or mismatched history",
      ));
    }
    check_rollback_database_header(writer.path())?;
    let checked = GuardedConnection::open(writer.path(), false)?;
    validate_database(&checked.connection, writer.path())?;
    let valid: bool = checked
      .connection
      .query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='operation_record' AND sql=?1)
          AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='trigger')",
        [RECORD_SCHEMA],
        |row| row.get(0),
      )
      .map_err(|e| sqlite_error("cannot check operation schema", writer.path(), e))?;
    checked.close()?;
    if !valid {
      return Err(invalid(writer.path(), "unexpected operation schema"));
    }
    writer.history = Some(history);
    Ok(writer)
  }
}

impl History {
  // Exact bytes bind every row and the schema, including an explicitly initialised empty table.
  fn checkpoint(database: Vec<u8>) -> Self {
    let mut complete = b"acknowledged v1\n".to_vec();
    complete.extend_from_slice(&database);
    Self { database, complete }
  }
}
