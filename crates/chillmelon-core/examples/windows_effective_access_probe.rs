#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
  use std::io::{self, Write};
  use std::path::PathBuf;

  use chillmelon_core::{
    ConfigurationStore, ConfirmDatabaseInitialisation, OperationStore, OperationStoreError,
  };
  use rusqlite::Connection;

  let mut args = std::env::args_os().skip(1);
  let home = PathBuf::from(args.next().ok_or("missing home directory")?);
  let mode = args.next().ok_or("missing journal mode")?;
  if args.next().is_some() {
    return Err("unexpected argument".into());
  }
  let mode = mode.to_str().ok_or("journal mode is not Unicode")?;
  if mode == "impersonated" {
    return test_impersonated_store(&home);
  }
  if mode != "delete" && mode != "wal" {
    return Err("mode must be delete, wal or impersonated".into());
  }

  ConfigurationStore::from_home(&home).setup()?;
  // Probe the original setup ACLs before any operation storage is opened.
  println!("configured");
  io::stdout().flush()?;
  let mut acknowledgement = String::new();
  io::stdin().read_line(&mut acknowledgement)?;
  if acknowledgement.trim() != "checked" {
    return Err("expected configuration access check".into());
  }
  let store = OperationStore::from_home(&home);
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
  if mode == "wal" {
    match store.validate() {
      Err(OperationStoreError::Invalid { path, detail })
        if path == home.join(".chillmelon/operations.sqlite3")
          && detail == "only rollback-journal databases can be opened" => {}
      Err(error) => return Err(format!("unexpected WAL validation failure: {error}").into()),
      Ok(()) => return Err("validation unexpectedly accepted a WAL-mode database".into()),
    }
  } else {
    store.validate()?;
  }
  Ok(())
}

#[cfg(windows)]
fn test_impersonated_store(home: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
  use std::io;

  use chillmelon_core::{
    ConfigurationStore, ConfirmDatabaseInitialisation, OperationStore, OperationStoreError,
  };
  use windows_sys::Win32::Security::{ImpersonateLoggedOnUser, RevertToSelf};

  let mut token_line = String::new();
  io::stdin().read_line(&mut token_line)?;
  let raw = token_line.trim().parse::<usize>()?;
  if raw == 0 {
    return Err("test token handle must not be null".into());
  }
  // SAFETY: Windows validates the handle duplicated into this process by the CI parent.
  // The process retains that handle until it exits.
  if unsafe { ImpersonateLoggedOnUser(raw as *mut std::ffi::c_void) } == 0 {
    return Err(io::Error::last_os_error().into());
  }
  let result = (|| -> Result<(), Box<dyn std::error::Error>> {
    ConfigurationStore::from_home(home).setup()?;
    let store = OperationStore::from_home(home);
    store.initialise(ConfirmDatabaseInitialisation)?;
    store.validate()?;
    Ok(())
  })();
  // SAFETY: the current thread is impersonating and no subsequent storage calls precede this.
  if unsafe { RevertToSelf() } == 0 {
    return Err(io::Error::last_os_error().into());
  }
  result?;
  match OperationStore::from_home(home).validate() {
    Err(OperationStoreError::InsecureStorage { path, detail })
      if path == home.join(".chillmelon")
        && detail == "owner is not the current user, SYSTEM or Administrators" => {}
    Ok(()) => {
      return Err(
        "the process identity unexpectedly accepted the impersonated user's store".into(),
      );
    }
    Err(error) => {
      return Err(format!("unexpected failure after reverting impersonation: {error}").into());
    }
  }
  println!("Impersonated-user storage setup and validation passed.");
  Ok(())
}

#[cfg(not(windows))]
fn main() {
  eprintln!("This probe requires Windows.");
  std::process::exit(1);
}
