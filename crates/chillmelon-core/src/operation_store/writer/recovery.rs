use super::{Fault, Point, Writer, sidecar_paths};
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../../../tests/support/crash.rs"]
mod crash;

fn inspect_twice(path: &Path, witness: &Path, expected: &[(i64, i64)]) {
  let database = fs::read(path).unwrap();
  let evidence = fs::read(witness).unwrap();
  assert!(!evidence.is_empty());
  for _ in 0..2 {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let records = db
      .prepare("SELECT plan, operation FROM operation_record ORDER BY plan, operation")
      .unwrap()
      .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
      .unwrap()
      .collect::<rusqlite::Result<Vec<_>>>()
      .unwrap();
    db.close().unwrap();
    assert_eq!(records, expected);
    assert_eq!(fs::read(path).unwrap(), database);
    assert_eq!(fs::read(witness).unwrap(), evidence);
  }
}

#[test]
fn errors_leave_the_session_closed_and_preserve_the_observed_outcome() {
  for (fault, committed) in [
    (Fault::Pending, false),
    (Fault::AfterCommit, true),
    (Fault::Complete, true),
  ] {
    let mut writer = Writer::new().unwrap();
    writer.append(10, 20, None).unwrap();
    let original = fs::read(writer.path()).unwrap();
    assert!(writer.append(11, 21, Some(fault)).is_err());
    let database = fs::read(writer.path()).unwrap();
    let witness = fs::read(writer.witness()).unwrap();
    let state = if fault == Fault::Complete {
      "complete"
    } else {
      "pending"
    };
    assert_eq!(witness, format!("{state} 11 21\n").as_bytes());
    if !committed {
      assert_eq!(database, original);
    }
    // A distinct request cannot be refused merely because its plan was consumed.
    assert!(writer.append(12, 22, None).is_err());
    assert_eq!(fs::read(writer.path()).unwrap(), database);
    assert_eq!(fs::read(writer.witness()).unwrap(), witness);
    let expected: &[(i64, i64)] = if committed {
      &[(10, 20), (11, 21)]
    } else {
      &[(10, 20)]
    };
    inspect_twice(writer.path(), writer.witness(), expected);
    refused_twice(writer.path());
  }
}

#[test]
fn known_duplicates_preserve_clean_history_and_allow_distinct_work() {
  for (plan, operation) in [(11, 21), (11, 22), (12, 21)] {
    let mut writer = Writer::new().unwrap();
    writer.append(11, 21, None).unwrap();
    let database = fs::read(writer.path()).unwrap();
    let witness = fs::read(writer.witness()).unwrap();
    assert_eq!(witness, b"complete 11 21\n");
    assert!(writer.append(plan, operation, None).is_err());
    assert_eq!(fs::read(writer.path()).unwrap(), database);
    assert_eq!(fs::read(writer.witness()).unwrap(), witness);
    inspect_twice(writer.path(), writer.witness(), &[(11, 21)]);
    writer.append(12, 22, None).unwrap();
    assert_eq!(fs::read(writer.witness()).unwrap(), b"complete 12 22\n");
    inspect_twice(writer.path(), writer.witness(), &[(11, 21), (12, 22)]);
  }
}

const STOP: &str = "CHILLMELON_TEST_WRITER_STOP";

#[test]
#[ignore = "only run by the guarded writer parent"]
fn guarded_child() {
  let Ok(stop) = std::env::var(STOP) else {
    return;
  };
  if stop == "Reopen" {
    let directory = PathBuf::from(std::env::var_os("CHILLMELON_REOPEN_DIR").unwrap());
    match Writer::reopen(&directory) {
      Ok(_) => println!("restart accepted"),
      Err(error) => {
        assert!(error.to_string().contains("guided recovery"), "{error}");
        println!("restart blocked");
      }
    }
    return;
  }
  let barrier = match stop.as_str() {
    "Flushed" => Some(Point::Flushed),
    "Committed" => Some(Point::Committed),
    "LostReply" | "Acknowledged" => None,
    _ => panic!("unknown barrier"),
  };
  let mut writer = Writer::new().unwrap();
  writer.append(10, 20, None).unwrap();
  let paths = serde_json::to_string(&(writer.path(), writer.witness())).unwrap();
  let pause = || {
    println!("guarded-ready={paths}");
    io::stdout().flush().unwrap();
    io::stdin().read_line(&mut String::new()).unwrap();
    panic!("parent left the barrier without terminating the child");
  };
  writer
    .append_observed(11, 21, None, |point| {
      if Some(point) == barrier {
        pause();
      }
    })
    .unwrap();
  if stop == "Acknowledged" {
    writer.acknowledge().unwrap();
  }
  pause();
}

fn interrupt(root: &Path, stop: &str) -> (PathBuf, PathBuf) {
  let paths = crash::interrupt(
    Command::new(std::env::current_exe().unwrap())
      .args([
        "--exact",
        "operation_store::writer::recovery::guarded_child",
        "--ignored",
        "--nocapture",
      ])
      .env("TMPDIR", root)
      .env("TMP", root)
      .env("TEMP", root)
      .env(STOP, stop),
    "guarded-ready=",
  );
  let (path, witness): (PathBuf, PathBuf) = serde_json::from_str(&paths).unwrap();
  assert!(path.starts_with(root) && witness.starts_with(root));
  (path, witness)
}

#[test]
fn killed_writer_leaves_one_outcome_without_replay() {
  for stop in ["Flushed", "Committed", "LostReply"] {
    let root = crate::private::tempdir().unwrap();
    let (path, witness) = interrupt(root.path(), stop);
    let lock = super::StorageLock::acquire_existing(path.parent().unwrap()).unwrap();
    let journal = sidecar_paths(&path).next().unwrap();
    let database = fs::read(&path).unwrap();
    let evidence = fs::read(&witness).unwrap();
    let state = if stop == "LostReply" {
      "complete"
    } else {
      "pending"
    };
    assert_eq!(evidence, format!("{state} 11 21\n").as_bytes());
    if stop == "Flushed" {
      let hot = fs::read(&journal).unwrap();
      // Inspect the overwritten pages and roll back only on disposable copies.
      let copy = root.path().join("copy.sqlite3");
      fs::write(&copy, &database).unwrap();
      inspect_twice(&copy, &witness, &[(10, 20), (11, 21)]);
      let sidecar = root.path().join("copy.sqlite3-journal");
      fs::write(&sidecar, &hot).unwrap();
      let db = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
      let count: i64 = db
        .query_row("SELECT count(*) FROM operation_record", [], |row| {
          row.get(0)
        })
        .unwrap();
      assert_eq!(count, 1);
      db.close().unwrap();
      assert!(!sidecar.try_exists().unwrap());
      inspect_twice(&copy, &witness, &[(10, 20)]);
      assert_eq!(fs::read(&journal).unwrap(), hot);
    } else {
      assert!(!journal.try_exists().unwrap());
      inspect_twice(&path, &witness, &[(10, 20), (11, 21)]);
    }
    assert_eq!(fs::read(&path).unwrap(), database);
    assert_eq!(fs::read(&witness).unwrap(), evidence);
    drop(lock);
    refused_twice(&path);
    root.close().unwrap();
  }
}

fn evidence(directory: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
  fs::read_dir(directory)
    .unwrap()
    .map(|entry| {
      let path = entry.unwrap().path();
      let bytes = fs::read(&path).unwrap();
      (path, bytes)
    })
    .collect()
}

fn fresh_check(directory: &Path, expected: &str) {
  let result = Command::new(std::env::current_exe().unwrap())
    .args([
      "--exact",
      "operation_store::writer::recovery::guarded_child",
      "--ignored",
      "--nocapture",
    ])
    .env(STOP, "Reopen")
    .env("CHILLMELON_REOPEN_DIR", directory)
    .output()
    .unwrap();
  assert!(result.status.success(), "{result:?}");
  assert!(
    String::from_utf8_lossy(&result.stdout).contains(expected),
    "{result:?}"
  );
}

fn refused_twice(path: &Path) {
  let directory = path.parent().unwrap();
  let before = evidence(directory);
  fresh_check(directory, "restart blocked");
  assert_eq!(evidence(directory), before);
  for _ in 0..2 {
    let result = Writer::reopen(directory).and_then(|mut w| w.append(12, 22, None));
    let message = result.unwrap_err().to_string();
    assert!(message.contains("guided recovery"), "{message}");
    assert!(message.contains("do not retry"), "{message}");
    assert_eq!(evidence(directory), before);
  }
}

#[test]
fn fresh_process_accepts_acknowledged_history_without_replay() {
  let root = crate::private::tempdir().unwrap();
  let (path, witness) = interrupt(root.path(), "Acknowledged");
  let directory = path.parent().unwrap();
  let before = evidence(directory);
  fresh_check(directory, "restart accepted");
  let mut writer = Writer::reopen(directory).unwrap();
  assert!(writer.append(11, 21, None).is_err());
  assert_eq!(evidence(directory), before);
  writer.append(12, 22, None).unwrap();
  inspect_twice(&path, &witness, &[(10, 20), (11, 21), (12, 22)]);
}

#[test]
fn restart_checks_both_generations_and_keeps_live_checks() {
  let writer = Writer::new().unwrap();
  let path = writer.path().to_owned();
  let witness = writer.witness().to_owned();
  let directory = path.parent().unwrap();
  let _home = writer.into_home();
  let mut first = Writer::reopen(directory).unwrap();
  first.append(11, 21, None).unwrap();
  first.acknowledge().unwrap();
  let old_db = fs::read(&path).unwrap();
  let old_witness = fs::read(&witness).unwrap();
  let mut second = Writer::reopen(directory).unwrap();
  second.append(10, 20, None).unwrap();
  second.acknowledge().unwrap();
  let new_db = fs::read(&path).unwrap();
  let new_witness = fs::read(&witness).unwrap();
  fs::write(&path, &old_db).unwrap();
  refused_twice(&path);
  fs::write(&path, &new_db).unwrap();
  fs::write(&witness, &old_witness).unwrap();
  refused_twice(&path);
  fs::write(&witness, &new_witness).unwrap();
  let mut live = Writer::reopen(directory).unwrap();
  fs::write(&path, &old_db).unwrap();
  fs::write(&witness, &old_witness).unwrap();
  let before = evidence(directory);
  assert!(live.append(12, 22, None).is_err());
  assert_eq!(evidence(directory), before);
  drop(live);
  // A fresh process has no independent evidence that the matching pair is stale.
  assert!(Writer::reopen(directory).is_ok());
}

#[test]
fn restart_never_initialises_missing_or_invalid_history() {
  for damage in [
    "missing db",
    "missing witness",
    "missing lock",
    "both",
    "db",
    "witness",
    "empty",
    "row",
    "schema",
  ] {
    let mut writer = Writer::new().unwrap();
    let path = writer.path().to_owned();
    let witness = writer.witness().to_owned();
    writer.append(10, 20, None).unwrap();
    writer.append(11, 21, None).unwrap();
    writer.acknowledge().unwrap();
    let _home = writer.into_home();
    match damage {
      "missing db" => fs::remove_file(&path).unwrap(),
      "missing witness" => fs::remove_file(&witness).unwrap(),
      "missing lock" => fs::remove_file(path.with_file_name("operations.lock")).unwrap(),
      "both" => {
        fs::remove_file(&path).unwrap();
        fs::remove_file(&witness).unwrap();
      }
      "db" => fs::write(&path, b"bad").unwrap(),
      "witness" => fs::write(&witness, [0xff]).unwrap(),
      "empty" => fs::write(&witness, []).unwrap(),
      "row" => {
        let db = Connection::open(&path).unwrap();
        db.execute("UPDATE operation_record SET operation=19 WHERE plan=10", [])
          .unwrap();
        db.close().unwrap();
      }
      "schema" => {
        let db = Connection::open(&path).unwrap();
        db.execute("DROP TABLE operation_record", []).unwrap();
        db.close().unwrap();
        let mut bad = b"acknowledged v1\n".to_vec();
        bad.extend(fs::read(&path).unwrap());
        fs::write(&witness, bad).unwrap();
      }
      _ => unreachable!(),
    }
    refused_twice(&path);
  }
}
