use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use rusqlite::Connection;

#[test]
fn keeps_expected_sidecars_visible_until_the_uncommitted_write_is_rolled_back() {
  for (mode, suffixes) in [
    ("delete", &["-journal"][..]),
    ("wal", &["-wal", "-shm"][..]),
  ] {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("operations.sqlite3");
    let mut child = Command::new(env!("CARGO_BIN_EXE_acl-sqlite-probe"))
      .arg(&path)
      .arg(mode)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::piped())
      .spawn()
      .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "ready");
    for suffix in suffixes {
      assert!(
        directory
          .path()
          .join(format!("operations.sqlite3{suffix}"))
          .is_file()
      );
    }
    writeln!(child.stdin.take().unwrap(), "finish").unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(
      result.status.success(),
      "{}",
      String::from_utf8_lossy(&result.stderr)
    );
    let connection = Connection::open(path).unwrap();
    let count: i64 = connection
      .query_row("SELECT COUNT(*) FROM probe", [], |row| row.get(0))
      .unwrap();
    assert_eq!(count, 0);
  }
}

#[test]
fn rejects_unknown_modes_without_creating_a_database() {
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().join("operations.sqlite3");
  let result = Command::new(env!("CARGO_BIN_EXE_acl-sqlite-probe"))
    .arg(&path)
    .arg("unknown")
    .output()
    .unwrap();
  assert!(!result.status.success());
  assert!(!path.exists());
}
