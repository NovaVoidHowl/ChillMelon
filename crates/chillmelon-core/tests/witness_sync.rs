#[path = "../../../tests/private.rs"]
pub mod private;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use Event::*;
use Fault::*;
use Phase::*;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

#[test]
fn pending_error_keeps_the_original_database() {
  for fault in [BeforeSync(Pending), AfterSync(Pending)] {
    let mut events = vec![Written(Pending), SyncRequested(Pending)];
    if fault == AfterSync(Pending) {
      events.push(Synced(Pending));
    }
    assert_eq!(trial(Some(fault), &events), (0, b"pending 1".to_vec()));
  }
}

#[test]
fn completion_error_can_look_exactly_like_success_on_reopen() {
  let clean = [
    Written(Pending),
    SyncRequested(Pending),
    Synced(Pending),
    Inserted,
    Committed,
    Written(Complete),
    SyncRequested(Complete),
    Synced(Complete),
  ];
  let control = trial(None, &clean);
  assert_eq!(control, (1, b"complete 1".to_vec()));
  assert_eq!(trial(Some(BeforeSync(Complete)), &clean[..7]), control);
  assert_eq!(trial(Some(AfterSync(Complete)), &clean), control);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
  Pending,
  Complete,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
  BeforeSync(Phase),
  AfterSync(Phase),
}

#[derive(Debug, PartialEq)]
enum Event {
  Written(Phase),
  SyncRequested(Phase),
  Synced(Phase),
  Inserted,
  Committed,
}

fn publish(
  path: &Path,
  phase: Phase,
  fault: Option<Fault>,
  events: &mut Vec<Event>,
) -> io::Result<()> {
  let mut file = File::options().write(true).truncate(true).open(path)?;
  file.write_all(match phase {
    Pending => b"pending 1",
    Complete => b"complete 1",
  })?;
  events.push(Written(phase));
  sync(&file, phase, fault, events)
}

fn sync(
  file: &File,
  phase: Phase,
  fault: Option<Fault>,
  events: &mut Vec<Event>,
) -> io::Result<()> {
  events.push(SyncRequested(phase));
  if fault == Some(BeforeSync(phase)) {
    return Err(io::Error::other("injected before sync"));
  }
  file.sync_all()?;
  events.push(Synced(phase));
  if fault == Some(AfterSync(phase)) {
    return Err(io::Error::other("injected after sync"));
  }
  Ok(())
}

fn attempt(
  mut db: Connection,
  witness: &Path,
  fault: Option<Fault>,
  events: &mut Vec<Event>,
) -> io::Result<()> {
  publish(witness, Pending, fault, events)?;
  let tx = db
    .transaction_with_behavior(TransactionBehavior::Immediate)
    .unwrap();
  tx.execute("INSERT INTO steps VALUES (1)", []).unwrap();
  events.push(Inserted);
  tx.commit().unwrap();
  events.push(Committed);
  db.close().unwrap();
  publish(witness, Complete, fault, events)
}

fn reopen(path: &Path, witness: &Path) -> (i64, Vec<u8>) {
  let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
  let (count, ones): (i64, i64) = db
    .query_row(
      "SELECT count(*), count(*) FILTER (WHERE step = 1) FROM steps",
      [],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();
  assert_eq!(count, ones);
  (count, fs::read(witness).unwrap())
}

fn trial(fault: Option<Fault>, expected: &[Event]) -> (i64, Vec<u8>) {
  let store = private::tempdir().unwrap();
  let history = private::tempdir().unwrap();
  let path = store.path().join("trial.sqlite3");
  let witness = history.path().join("witness");
  let db = Connection::open(&path).unwrap();
  db.execute_batch(
    "PRAGMA journal_mode=DELETE; PRAGMA synchronous=EXTRA;
    CREATE TABLE steps(step INTEGER NOT NULL);",
  )
  .unwrap();
  let profile: (String, i64) = db
    .query_row(
      "SELECT * FROM pragma_journal_mode, pragma_synchronous",
      [],
      |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap();
  assert_eq!(profile, ("delete".into(), 3));
  let original = fs::read(&path).unwrap();
  let mut file = File::create_new(&witness).unwrap();
  file.write_all(b"complete 0").unwrap();
  file.sync_all().unwrap();
  drop(file);

  let mut events = Vec::new();
  let result = attempt(db, &witness, fault, &mut events);
  match fault {
    None => result.unwrap(),
    Some(BeforeSync(_)) => assert_eq!(result.unwrap_err().to_string(), "injected before sync"),
    Some(AfterSync(_)) => assert_eq!(result.unwrap_err().to_string(), "injected after sync"),
  }
  assert_eq!(events, expected);
  let image = fs::read(&path).unwrap();
  let first = reopen(&path, &witness);
  assert_eq!(reopen(&path, &witness), first);
  assert_eq!(fs::read(&path).unwrap(), image);
  if first.0 == 0 {
    assert_eq!(image, original);
  }
  first
}
