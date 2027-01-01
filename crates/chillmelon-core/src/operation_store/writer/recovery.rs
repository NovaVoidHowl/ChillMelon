use super::{Fault, Point, Writer, sidecar_paths, try_storage_lock};
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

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
  let barrier = match stop.as_str() {
    "Flushed" => Some(Point::Flushed),
    "Committed" => Some(Point::Committed),
    "LostReply" => None,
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
  assert_eq!(stop, "LostReply");
  pause();
}

fn interrupt(root: &Path, stop: &str) -> (PathBuf, PathBuf) {
  let mut child = Command::new(std::env::current_exe().unwrap())
    .args([
      "--exact",
      "operation_store::writer::recovery::guarded_child",
      "--ignored",
      "--nocapture",
    ])
    .env("TMPDIR", root)
    .env(STOP, stop)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let stdout = child.stdout.take().unwrap();
  let (sender, receiver) = mpsc::channel();
  let reader = std::thread::spawn(move || {
    for line in BufReader::new(stdout).lines() {
      if let Some((_, paths)) = line.unwrap().split_once("guarded-ready=") {
        let _ = sender.send(paths.to_owned());
        break;
      }
    }
  });
  let ready = receiver.recv_timeout(Duration::from_secs(15));
  let killed = child.kill();
  let status = child.wait().unwrap();
  reader.join().unwrap();
  let paths = ready.expect("guarded writer did not reach the requested barrier");
  killed.unwrap();
  assert!(!status.success());
  let (path, witness): (PathBuf, PathBuf) = serde_json::from_str(&paths).unwrap();
  assert!(path.starts_with(root) && witness.starts_with(root));
  (path, witness)
}

#[test]
fn killed_writer_leaves_one_outcome_without_replay() {
  for stop in ["Flushed", "Committed", "LostReply"] {
    let root = crate::private::tempdir().unwrap();
    let (path, witness) = interrupt(root.path(), stop);
    let _lock = try_storage_lock(path.parent().unwrap()).unwrap();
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
  }
}
