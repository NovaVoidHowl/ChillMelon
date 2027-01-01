use super::*;
use std::os::unix::fs::OpenOptionsExt;

impl Writer {
  pub(super) fn new() -> Result<Self, OperationStoreError> {
    let home = crate::private::tempdir()
      .map_err(|e| io_error("cannot create synthetic home", &std::env::temp_dir(), e))?;
    ConfigurationStore::from_home(home.path())
      .setup()
      .map_err(OperationStoreError::Configuration)?;
    OperationStore::from_home(home.path()).initialise(ConfirmDatabaseInitialisation)?;
    let directory = home.path().join(".chillmelon");
    let _lock = StorageLock::acquire(&directory)?;
    let database = directory.join("operations.sqlite3");
    // Only the fresh fixture receives the candidate schema. Never migrate an existing store.
    let mut db = GuardedConnection::open(&database, true)?;
    ensure_sqlite_writable(&db.connection, &database)?;
    configure(&db.connection, &database)?;
    validate_database(&db.connection, &database)?;
    let sql = |e| sqlite_error("cannot initialise synthetic records", &database, e);
    let tx = db.connection.transaction().map_err(sql)?;
    tx.execute_batch(
      "CREATE TABLE operation_record (
          plan INTEGER PRIMARY KEY CHECK(plan > 0),
          operation INTEGER NOT NULL UNIQUE CHECK(operation > 0)
        ) STRICT",
    )
    .map_err(sql)?;
    check_existing_sidecars(&database)?;
    tx.commit().map_err(sql)?;
    db.close()?;
    let witness = directory.join("operations.witness");
    let file = fs::OpenOptions::new()
      .create_new(true)
      .read(true)
      .write(true)
      .mode(0o600)
      .open(&witness)
      .map_err(|e| io_error("cannot create witness", &witness, e))?;
    let mut writer = Self {
      _home: home,
      directory,
      database,
      witness,
      file,
      history: None,
    };
    let history = History {
      database: writer.snapshot()?,
      complete: "empty\n".into(),
    };
    writer.publish(&history.complete, false)?;
    writer.history = Some(history);
    Ok(writer)
  }

  pub(super) fn append(
    &mut self,
    plan: i64,
    operation: i64,
    fault: Option<Fault>,
  ) -> Result<(), OperationStoreError> {
    self.append_observed(plan, operation, fault, |_| {})
  }
}
