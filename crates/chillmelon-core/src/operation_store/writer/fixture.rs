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
