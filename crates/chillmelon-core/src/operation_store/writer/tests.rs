use super::*;

fn rows(writer: &Writer) -> i64 {
  let db = GuardedConnection::open(writer.path(), false).unwrap();
  let count = db
    .connection
    .query_row("SELECT count(*) FROM operation_record", [], |row| {
      row.get(0)
    })
    .unwrap();
  db.close().unwrap();
  count
}

#[test]
fn missing_lock_blocks_acquisition_reopen_and_live_writes() {
  let home = Writer::new().unwrap().into_home();
  let directory = home.path().join(".chillmelon");
  let lock = directory.join("operations.lock");
  assert!(lock.is_file());
  let mut writer = Writer::reopen(&directory).unwrap();
  fs::remove_file(&lock).unwrap();
  assert!(matches!(
    StorageLock::acquire_existing(&directory),
    Err(OperationStoreError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound
  ));
  assert!(!lock.try_exists().unwrap());
  assert!(writer.append(1, 10, None).is_err());
  assert!(!lock.try_exists().unwrap());
  drop(writer);
  assert!(Writer::reopen(&directory).is_err());
  assert!(!lock.try_exists().unwrap());
}

#[test]
fn duplicates_preserve_history_and_allow_the_next_plan() {
  let mut writer = Writer::new().unwrap();
  writer.append(1, 10, None).unwrap();
  writer.append(2, 20, None).unwrap();
  let database = fs::read(writer.path()).unwrap();
  let witness = fs::read(writer.witness()).unwrap();
  for (plan, operation) in [(1, 10), (1, 30), (3, 20)] {
    assert!(writer.append(plan, operation, None).is_err());
    assert_eq!(fs::read(writer.path()).unwrap(), database);
    assert_eq!(fs::read(writer.witness()).unwrap(), witness);
    assert_eq!(rows(&writer), 2);
  }
  writer.append(3, 30, None).unwrap();
  assert_eq!(rows(&writer), 3);
}

#[test]
fn uncertain_attempt_never_allows_another_write() {
  for (point, count, state) in [
    (Fault::Pending, 0, "pending"),
    (Fault::AfterCommit, 1, "pending"),
    (Fault::Complete, 1, "complete"),
  ] {
    let mut writer = Writer::new().unwrap();
    assert!(writer.append(1, 10, Some(point)).is_err());
    let witness = fs::read_to_string(writer.witness()).unwrap();
    assert!(witness.starts_with(state));
    assert_eq!(rows(&writer), count);
    assert!(writer.append(2, 20, None).is_err());
    assert_eq!(fs::read_to_string(writer.witness()).unwrap(), witness);
    assert_eq!(rows(&writer), count);
  }
}

#[test]
fn matching_rollback_does_not_restore_authority() {
  let mut writer = Writer::new().unwrap();
  writer.append(1, 10, None).unwrap();
  let database = fs::read(writer.path()).unwrap();
  let witness = fs::read(writer.witness()).unwrap();
  writer.append(2, 20, None).unwrap();
  fs::write(writer.path(), &database).unwrap();
  fs::write(writer.witness(), &witness).unwrap();
  assert!(writer.append(3, 30, None).is_err());
  assert_eq!(fs::read(writer.path()).unwrap(), database);
  assert_eq!(fs::read(writer.witness()).unwrap(), witness);
}

#[test]
fn barriers_hold_the_lock_and_pending_witness() {
  let mut writer = Writer::new().unwrap();
  let path = writer.path().to_owned();
  let witness = writer.witness().to_owned();
  let mut seen = Vec::new();
  writer
    .append_observed(1, 10, None, |point| {
      assert!(try_storage_lock(path.parent().unwrap(), false).is_err());
      assert!(fs::read_to_string(&witness).unwrap().starts_with("pending"));
      assert_eq!(
        sidecar_paths(&path).next().unwrap().exists(),
        point == Point::Flushed
      );
      seen.push(point);
    })
    .unwrap();
  assert_eq!(seen, [Point::Flushed, Point::Committed]);
}

#[test]
fn linked_witness_stops_before_insert() {
  let mut writer = Writer::new().unwrap();
  let before = fs::read(writer.path()).unwrap();
  fs::hard_link(
    writer.witness(),
    writer.directory.parent().unwrap().join("alias"),
  )
  .unwrap();
  assert!(writer.append(1, 10, None).is_err());
  assert_eq!(fs::read(writer.path()).unwrap(), before);
}

#[cfg(windows)]
#[test]
fn windows_pins_both_files_and_reports_file_sync_only() {
  let mut writer = Writer::new().unwrap();
  assert!(same_file(&writer.file, &writer.database_guard, writer.path()).is_err());
  for path in [writer.path(), writer.witness()] {
    assert!(
      fs::rename(path, path.with_extension("moved")).is_err(),
      "{}",
      path.display()
    );
  }
  assert_eq!(writer.append(1, 10, None).unwrap(), SyncScope::FilesOnly);
  drop(writer.database_guard);
  drop(writer.file);
  for path in [writer.database, writer.witness] {
    fs::rename(&path, path.with_extension("moved")).unwrap();
    fs::rename(path.with_extension("moved"), path).unwrap();
  }
}

#[cfg(windows)]
#[test]
fn relaxed_witness_acl_ends_the_session_before_publication() {
  let mut writer = Writer::new().unwrap();
  let database = fs::read(writer.path()).unwrap();
  let witness = fs::read(writer.witness()).unwrap();
  let status = std::process::Command::new("icacls")
    .arg(writer.witness())
    .args(["/grant", "*S-1-1-0:R"])
    .status()
    .unwrap();
  assert!(status.success());
  assert!(matches!(
    writer.append(1, 10, None),
    Err(OperationStoreError::InsecureStorage { path, .. }) if path == writer.witness()
  ));
  assert!(writer.history.is_none());
  assert_eq!(fs::read(writer.path()).unwrap(), database);
  assert_eq!(fs::read(writer.witness()).unwrap(), witness);
}

#[cfg(windows)]
#[test]
fn snapshot_closes_once_and_keeps_the_first_error() {
  let writer = Writer::new().unwrap();
  let path = writer.path();
  let check = |file| {
    let mut calls = 0;
    let error = writer
      .snapshot_and_close(file, |file, path| {
        calls += 1;
        close_file(file, path).unwrap();
        Err(invalid(path, "injected close failure"))
      })
      .unwrap_err();
    assert_eq!(calls, 1);
    match error {
      OperationStoreError::Invalid { detail, .. } => detail,
      OperationStoreError::Io { action, .. } => action.to_owned(),
      other => panic!("unexpected snapshot error: {other}"),
    }
  };
  assert_eq!(
    check(private_file(writer.witness()).unwrap()),
    "private file replaced"
  );
  // FlushFileBuffers requires write access. Reading requires read access.
  assert_eq!(check(fs::File::open(path).unwrap()), "cannot sync database");
  assert_eq!(
    check(fs::OpenOptions::new().write(true).open(path).unwrap()),
    "cannot read database"
  );
  assert_eq!(check(private_file(path).unwrap()), "injected close failure");
}
