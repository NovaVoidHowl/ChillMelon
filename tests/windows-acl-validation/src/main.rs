use std::error::Error;
use std::io::{self, Write};

use rusqlite::Connection;

fn main() -> Result<(), Box<dyn Error>> {
  let mut args = std::env::args_os().skip(1);
  let path = args.next().ok_or("missing database path")?;
  let mode = args.next().ok_or("missing journal mode")?;
  if args.next().is_some() {
    return Err("unexpected argument".into());
  }
  let mode = mode.to_str().ok_or("journal mode is not Unicode")?;
  if mode != "delete" && mode != "wal" {
    return Err("journal mode must be delete or wal".into());
  }

  let mut connection = Connection::open(path)?;
  let actual: String =
    connection.pragma_update_and_check(None, "journal_mode", mode, |row| row.get(0))?;
  if !actual.eq_ignore_ascii_case(mode) {
    return Err(format!("requested {mode} journal mode but SQLite selected {actual}").into());
  }
  connection.execute_batch("CREATE TABLE probe (value TEXT NOT NULL)")?;
  let transaction = connection.transaction()?;
  transaction.execute("INSERT INTO probe VALUES ('uncommitted')", [])?;
  println!("ready");
  io::stdout().flush()?;
  let mut signal = String::new();
  io::stdin().read_line(&mut signal)?;
  if signal.trim() != "finish" {
    return Err("expected finish signal".into());
  }
  transaction.rollback()?;
  Ok(())
}
