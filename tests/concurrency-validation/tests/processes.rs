use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn run(root: &std::path::Path, args: &[&str]) {
  let output = Command::new(env!("CARGO_BIN_EXE_concurrency-eval"))
    .arg(root)
    .args(args)
    .output()
    .unwrap();
  assert!(
    output.status.success(),
    "command failed: {}",
    String::from_utf8_lossy(&output.stderr)
  );
}

fn verify(backend: &str) {
  let directory = tempfile::tempdir().unwrap();
  let root = directory.path();
  run(root, &[backend, "init"]);
  let start = Instant::now();
  let mut children = Vec::new();
  for _ in 0..8 {
    children.push(
      Command::new(env!("CARGO_BIN_EXE_concurrency-eval"))
        .arg(root)
        .args([backend, "increment", "50"])
        .spawn()
        .unwrap(),
    );
  }
  for _ in 0..2 {
    children.push(
      Command::new(env!("CARGO_BIN_EXE_concurrency-eval"))
        .arg(root)
        .args([backend, "read", "100"])
        .spawn()
        .unwrap(),
    );
  }
  for mut child in children {
    assert!(child.wait().unwrap().success(), "{backend} worker failed");
  }
  run(root, &[backend, "check", "400"]);
  eprintln!("{backend}: 400 concurrent updates in {:?}", start.elapsed());

  let mut holder = Command::new(env!("CARGO_BIN_EXE_concurrency-eval"))
    .arg(root)
    .args([backend, "hold"])
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let mut ready = String::new();
  BufReader::new(holder.stdout.take().unwrap())
    .read_line(&mut ready)
    .unwrap();
  assert_eq!(ready.trim(), "ready");
  let mut reader = Command::new(env!("CARGO_BIN_EXE_concurrency-eval"))
    .arg(root)
    .args([backend, "read", "1"])
    .spawn()
    .unwrap();
  let deadline = Instant::now() + Duration::from_secs(2);
  let mut reader_status = None;
  while Instant::now() < deadline {
    if let Some(status) = reader.try_wait().unwrap() {
      reader_status = Some(status);
      break;
    }
    std::thread::sleep(Duration::from_millis(10));
  }
  holder.kill().unwrap();
  holder.wait().unwrap();
  match reader_status {
    Some(status) => {
      assert_eq!(backend, "sqlite", "YAML reader bypassed the exclusive lock");
      assert!(status.success());
    }
    None => {
      let status = reader.wait().unwrap();
      assert!(status.success());
      assert_eq!(
        backend, "yaml",
        "SQLite reader did not complete during a write"
      );
    }
  }
  run(root, &[backend, "check", "400"]);
  run(root, &[backend, "increment", "1"]);
  run(root, &[backend, "check", "401"]);
  assert!(start.elapsed() < Duration::from_secs(120));
}

#[test]
fn yaml_lock_and_atomic_replace() {
  verify("yaml");
}

#[test]
fn sqlite_transaction() {
  verify("sqlite");
}
