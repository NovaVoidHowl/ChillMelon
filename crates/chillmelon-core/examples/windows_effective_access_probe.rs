#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  use std::io::{self, Write};
  use std::path::PathBuf;

  use chillmelon_core::{
    ConfigurationStore, ConfirmDatabaseInitialisation, ConfirmDirectoryPermissionChange,
    OperationStore,
  };
  use rusqlite::Connection;

  let mut args = std::env::args_os().skip(1);
  let home = PathBuf::from(args.next().ok_or("missing home directory")?);
  let mode = args.next().ok_or("missing journal mode")?;
  if args.next().is_some() {
    return Err("unexpected argument".into());
  }
  let mode = mode.to_str().ok_or("journal mode is not Unicode")?;
  if mode != "delete" && mode != "wal" {
    return Err("journal mode must be delete or wal".into());
  }

  ConfigurationStore::from_home(&home).setup()?;
  let store = OperationStore::from_home(&home);
  store.protect_directory(ConfirmDirectoryPermissionChange)?;
  store.initialise(ConfirmDatabaseInitialisation)?;
  store.validate()?;
  let mut connection = Connection::open(home.join(".chillmelon/operations.sqlite3"))?;
  let actual: String =
    connection.pragma_update_and_check(None, "journal_mode", mode, |row| row.get(0))?;
  if !actual.eq_ignore_ascii_case(mode) {
    return Err(format!("requested {mode} journal mode but SQLite selected {actual}").into());
  }
  let transaction = connection.transaction()?;
  transaction.execute(
    "UPDATE storage_identity SET name = 'temporary uncommitted value'",
    [],
  )?;
  println!("ready");
  io::stdout().flush()?;
  let mut signal = String::new();
  io::stdin().read_line(&mut signal)?;
  if signal.trim() != "finish" {
    return Err("expected finish signal".into());
  }
  transaction.rollback()?;
  drop(connection);
  store.validate()?;
  Ok(())
}

#[cfg(not(windows))]
fn main() {
  eprintln!("This probe requires Windows.");
  std::process::exit(1);
}
