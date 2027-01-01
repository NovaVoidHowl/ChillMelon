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
      assert!(try_storage_lock(path.parent().unwrap()).is_err());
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
  fs::hard_link(writer.witness(), writer.witness().with_extension("alias")).unwrap();
  assert!(writer.append(1, 10, None).is_err());
  assert_eq!(fs::read(writer.path()).unwrap(), before);
}
