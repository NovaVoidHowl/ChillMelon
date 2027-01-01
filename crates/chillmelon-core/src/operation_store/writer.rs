//! Qualification candidate. No constructor accepts an existing home or history.
use super::*;
use rusqlite::config::DbConfig::*;
use std::io::{Seek, Write};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{close_file, private_file, same_file};

#[derive(Debug, PartialEq, Eq)]
enum SyncScope {
  #[cfg(target_os = "linux")]
  FilesAndDirectory,
  #[cfg(windows)]
  FilesOnly,
}

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod tests;

// Compile-check the restricted signature without exposing a constructor or write API.
#[cfg(not(test))]
const _: fn(&mut Writer, i64, i64) -> Result<SyncScope, OperationStoreError> =
  Writer::append_observed;

#[cfg(test)]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Point {
  Flushed,
  Committed,
}

#[cfg(test)]
#[derive(PartialEq, Eq, Clone, Copy)]
enum Fault {
  Pending,
  AfterCommit,
  Complete,
}

struct History {
  database: Vec<u8>,
  complete: String,
}

struct Writer {
  directory: PathBuf,
  database: PathBuf,
  witness: PathBuf,
  file: fs::File,
  #[cfg(windows)]
  database_guard: fs::File,
  history: Option<History>,
  // Release all no-delete handles before TempDir cleanup.
  #[cfg(test)]
  _home: tempfile::TempDir,
}

impl Writer {
  fn path(&self) -> &Path {
    &self.database
  }
  fn witness(&self) -> &Path {
    &self.witness
  }

  fn snapshot(&self) -> Result<Vec<u8>, OperationStoreError> {
    let path = self.path();
    refuse_existing_sidecars(path)?;
    let inspect = |e| io_error("cannot inventory operation storage", &self.directory, e);
    for entry in fs::read_dir(&self.directory).map_err(inspect)? {
      let entry = entry.map_err(inspect)?;
      if !matches!(
        entry.file_name().to_str(),
        Some(
          "operations.sqlite3"
            | "operations.lock"
            | "operations.witness"
            | "config.yaml"
            | "config.lock"
        )
      ) {
        return Err(invalid(&entry.path(), "unexpected storage artefact"));
      }
    }
    let file = private_file(path)?;
    #[cfg(windows)]
    return self.snapshot_and_close(file, close_file);
    #[cfg(target_os = "linux")]
    self.read_snapshot(&file)
  }

  #[cfg(windows)]
  fn snapshot_and_close(
    &self,
    file: fs::File,
    close: impl FnOnce(fs::File, &Path) -> Result<(), OperationStoreError>,
  ) -> Result<Vec<u8>, OperationStoreError> {
    let result = self.read_snapshot(&file);
    let closed = close(file, self.path());
    result.and_then(|bytes| closed.map(|()| bytes))
  }

  fn read_snapshot(&self, mut file: &fs::File) -> Result<Vec<u8>, OperationStoreError> {
    let path = self.path();
    #[cfg(windows)]
    same_file(&self.database_guard, file, path)?;
    file
      .sync_all()
      .map_err(|e| io_error("cannot sync database", path, e))?;
    let mut bytes = Vec::new();
    file
      .read_to_end(&mut bytes)
      .map_err(|e| io_error("cannot read database", path, e))?;
    Ok(bytes)
  }

  fn check_witness(&self) -> Result<fs::File, OperationStoreError> {
    let path = self.witness();
    let file = private_file(path)?;
    same_file(&self.file, &file, path)?;
    Ok(file)
  }

  #[cfg(target_os = "linux")]
  fn sync_directory(&self) -> Result<(), OperationStoreError> {
    let dir = &self.directory;
    check_initialisation_directory(dir)?;
    fs::File::open(dir)
      .and_then(|f| f.sync_all())
      .map_err(|e| io_error("cannot sync storage directory", dir, e))
  }

  fn publish(
    &mut self,
    text: &str,
    #[cfg(test)] fail: bool,
  ) -> Result<SyncScope, OperationStoreError> {
    #[cfg(target_os = "linux")]
    self.check_witness()?;
    #[cfg(target_os = "linux")]
    let file = &mut self.file;
    #[cfg(windows)]
    let mut file = self.check_witness()?;
    file
      .rewind()
      .and_then(|()| file.write_all(text.as_bytes()))
      .and_then(|()| file.set_len(text.len() as u64))
      .and_then(|()| file.sync_all())
      .map_err(|e| io_error("cannot persist witness", self.witness(), e))?;
    #[cfg(windows)]
    close_file(file, self.witness())?;
    #[cfg(test)]
    if fail {
      return Err(invalid(self.witness(), "injected witness sync error"));
    }
    #[cfg(target_os = "linux")]
    {
      self.sync_directory()?;
      Ok(SyncScope::FilesAndDirectory)
    }
    #[cfg(windows)]
    Ok(SyncScope::FilesOnly)
  }

  fn append_observed(
    &mut self,
    plan: i64,
    operation: i64,
    #[cfg(test)] fault: Option<Fault>,
    #[cfg(test)] mut observe: impl FnMut(Point),
  ) -> Result<SyncScope, OperationStoreError> {
    // Consume authority before any fallible work. Never reconstruct it from local files.
    let previous = self
      .history
      .take()
      .ok_or_else(|| invalid(self.path(), "history uncertain"))?;
    let path = self.database.clone();
    let _lock = StorageLock::acquire(&self.directory)?;
    let mut witness = String::new();
    let mut current = self.check_witness()?;
    current
      .read_to_string(&mut witness)
      .map_err(|e| io_error("cannot read witness", self.witness(), e))?;
    #[cfg(windows)]
    close_file(current, self.witness())?;
    #[cfg(target_os = "linux")]
    drop(current);
    if witness != previous.complete || self.snapshot()? != previous.database {
      return Err(invalid(&path, "unexpected operation history"));
    }
    check_rollback_database_header(&path)?;
    let checked = GuardedConnection::open(&path, false)?;
    validate_database(&checked.connection, &path)?;
    checked.close()?;
    let mut db = GuardedConnection::open(&path, true)?;
    ensure_sqlite_writable(&db.connection, &path)?;
    configure(&db.connection, &path)?;
    let sql = |e| sqlite_error("cannot record operation", &path, e);
    let tx = db
      .connection
      .transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)
      .map_err(sql)?;
    let duplicate: bool = tx
      .query_row(
        "SELECT EXISTS(SELECT 1 FROM operation_record WHERE plan = ?1 OR operation = ?2)",
        [plan, operation],
        |row| row.get(0),
      )
      .map_err(sql)?;
    if duplicate {
      // Nothing was published. Restore authority only after a clean refusal.
      tx.rollback().map_err(sql)?;
      db.close()?;
      refuse_existing_sidecars(&path)?;
      self.history = Some(previous);
      return Err(invalid(&path, "plan or operation already recorded"));
    }
    #[cfg(test)]
    let fail_pending = fault == Some(Fault::Pending);
    self.publish(
      &format!("pending {plan} {operation}\n"),
      #[cfg(test)]
      fail_pending,
    )?;
    tx.execute(
      "INSERT INTO operation_record(plan, operation) VALUES (?1, ?2)",
      [plan, operation],
    )
    .map_err(sql)?;
    tx.cache_flush().map_err(sql)?;
    // SQLite still owns the rollback journal. Validate it before commit.
    check_existing_sidecars(&path)?;
    #[cfg(test)]
    observe(Point::Flushed);
    tx.commit().map_err(sql)?;
    #[cfg(test)]
    observe(Point::Committed);
    db.close()?;
    #[cfg(test)]
    if fault == Some(Fault::AfterCommit) {
      return Err(invalid(&path, "injected lost reply"));
    }
    let database = self.snapshot()?;
    #[cfg(target_os = "linux")]
    self.sync_directory()?;
    let complete = format!("complete {plan} {operation}\n");
    #[cfg(test)]
    let fail_complete = fault == Some(Fault::Complete);
    let scope = self.publish(
      &complete,
      #[cfg(test)]
      fail_complete,
    )?;
    self.history = Some(History { database, complete });
    Ok(scope)
  }
}

#[cfg(target_os = "linux")]
fn same_file(held: &fs::File, named: &fs::File, path: &Path) -> Result<(), OperationStoreError> {
  use std::os::unix::fs::MetadataExt;
  let identity = |file: &fs::File| {
    file
      .metadata()
      .map(|m| (m.dev(), m.ino()))
      .map_err(|e| io_error("cannot inspect witness", path, e))
  };
  if identity(held)? != identity(named)? {
    return Err(invalid(path, "witness replaced"));
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn private_file(path: &Path) -> Result<fs::File, OperationStoreError> {
  use rustix::fs::{Mode, OFlags, open};
  let file = fs::File::from(
    open(
      path,
      OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
      Mode::empty(),
    )
    .map_err(|e| io_error("cannot open private file", path, e.into()))?,
  );
  let metadata = file
    .metadata()
    .map_err(|e| io_error("cannot inspect private file", path, e))?;
  check_private_file(path, &metadata, rustix::process::geteuid().as_raw())?;
  Ok(file)
}

fn configure(db: &Connection, path: &Path) -> Result<(), OperationStoreError> {
  let sql = |e| sqlite_error("cannot configure operation writer", path, e);
  for (setting, expected) in [
    (SQLITE_DBCONFIG_DEFENSIVE, true),
    (SQLITE_DBCONFIG_TRUSTED_SCHEMA, false),
    (SQLITE_DBCONFIG_ENABLE_FKEY, true),
  ] {
    if db.set_db_config(setting, expected).map_err(sql)? != expected {
      return Err(invalid(path, "unexpected SQLite configuration"));
    }
  }
  let mode: String = db
    .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
    .map_err(sql)?;
  db.pragma_update(None, "synchronous", "EXTRA")
    .map_err(sql)?;
  let sync: i32 = db
    .pragma_query_value(None, "synchronous", |row| row.get(0))
    .map_err(sql)?;
  if mode != "delete" || sync != 3 {
    return Err(invalid(path, "requires DELETE and EXTRA"));
  }
  Ok(())
}
