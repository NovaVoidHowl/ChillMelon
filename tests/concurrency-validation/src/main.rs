use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Serialize, Deserialize)]
struct State {
  counter: u64,
}

fn yaml_lock(root: &Path, write: bool) -> Result<File> {
  let file = OpenOptions::new()
    .read(true)
    .write(true)
    .create(true)
    .truncate(false)
    .open(root.join("config.lock"))?;
  if write {
    file.lock()?;
  } else {
    file.lock_shared()?;
  }
  Ok(file)
}

fn yaml_read(root: &Path) -> Result<u64> {
  let contents = fs::read_to_string(root.join("config.yaml"))?;
  Ok(serde_saphyr::from_str::<State>(&contents)?.counter)
}

fn yaml_stage(root: &Path, counter: u64) -> Result<tempfile::NamedTempFile> {
  let mut temporary = tempfile::NamedTempFile::new_in(root)?;
  temporary.write_all(serde_saphyr::to_string(&State { counter })?.as_bytes())?;
  temporary.as_file().sync_all()?;
  Ok(temporary)
}

fn yaml_write(root: &Path, counter: u64) -> Result<()> {
  yaml_stage(root, counter)?.persist(root.join("config.yaml"))?;
  Ok(())
}

fn database(root: &Path) -> Result<Connection> {
  let connection = Connection::open(root.join("state.sqlite"))?;
  connection.busy_timeout(Duration::from_secs(30))?;
  Ok(connection)
}

fn main() -> Result<()> {
  let args: Vec<_> = std::env::args().collect();
  let root = Path::new(&args[1]);
  let backend = args[2].as_str();
  let action = args[3].as_str();
  match (backend, action) {
    ("yaml", "init") => {
      let _lock = yaml_lock(root, true)?;
      yaml_write(root, 0)?;
    }
    ("sqlite", "init") => {
      let db = database(root)?;
      db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE state (counter INTEGER NOT NULL); INSERT INTO state VALUES (0);")?;
    }
    ("yaml", "increment") => {
      for _ in 0..args[4].parse::<u64>()? {
        let _lock = yaml_lock(root, true)?;
        yaml_write(root, yaml_read(root)? + 1)?;
      }
    }
    ("sqlite", "increment") => {
      let mut db = database(root)?;
      for _ in 0..args[4].parse::<u64>()? {
        let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let counter: i64 =
          transaction.query_row("SELECT counter FROM state", [], |row| row.get(0))?;
        transaction.execute("UPDATE state SET counter = ?1", [counter + 1])?;
        transaction.commit()?;
      }
    }
    ("yaml", "read") => {
      for _ in 0..args[4].parse::<u64>()? {
        let _lock = yaml_lock(root, false)?;
        yaml_read(root)?;
      }
    }
    ("sqlite", "read") => {
      let db = database(root)?;
      for _ in 0..args[4].parse::<u64>()? {
        db.query_row("SELECT counter FROM state", [], |row| row.get::<_, i64>(0))?;
      }
    }
    ("yaml", "check") => {
      let _lock = yaml_lock(root, false)?;
      assert_eq!(yaml_read(root)?, args[4].parse::<u64>()?);
    }
    ("sqlite", "check") => {
      let db = database(root)?;
      let count: i64 = db.query_row("SELECT counter FROM state", [], |row| row.get(0))?;
      assert_eq!(count, args[4].parse::<i64>()?);
    }
    ("yaml", "hold") => {
      let _lock = yaml_lock(root, true)?;
      let _staged = yaml_stage(root, yaml_read(root)? + 1)?;
      println!("ready");
      io::stdout().flush()?;
      std::thread::sleep(Duration::from_secs(120));
    }
    ("sqlite", "hold") => {
      let mut db = database(root)?;
      let transaction = db.transaction()?;
      transaction.execute("UPDATE state SET counter = counter + 1", [])?;
      println!("ready");
      io::stdout().flush()?;
      std::thread::sleep(Duration::from_secs(120));
    }
    _ => return Err(format!("unsupported backend/action: {backend} {action}").into()),
  }
  Ok(())
}
