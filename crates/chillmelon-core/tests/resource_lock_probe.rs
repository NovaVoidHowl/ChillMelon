//! Test-only lock protocol in one private home. No application state.
//! Simulated intent survives process death, with no claim of disk durability.
#![cfg(any(target_os = "linux", windows))]

#[path = "../../../tests/private.rs"]
pub mod private;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const INITIAL: Duration = Duration::from_secs(10);
const QUICK: Duration = Duration::from_millis(80);

fn home() -> tempfile::TempDir {
  let dir = private::tempdir().unwrap();
  for name in [
    "locks",
    "Game/Mods",
    "Game/Other",
    "Game2",
    "Backup",
    "Stage",
    "Rollback",
  ] {
    private::create_dir_all(dir.path().join(name)).unwrap();
  }
  private::write_config(dir.path().join("Game/file"), b"original").unwrap();
  private::write_config(dir.path().join("intent"), b"clear").unwrap();
  dir
}

#[test]
fn cross_process_scope_and_sibling_progress() {
  let dir = home();
  let root = dir.path();
  for (held, blocked, free) in [
    ("Game", "Game/Mods", "Game2"),
    #[cfg(windows)]
    ("Game", "game/mods", "Game2"),
    ("Game/Mods", "Game", "Game/Other"),
    ("Game/New/a", "Game/New/b", "Game/Mods"),
    ("Game,Backup", "Game2,Backup", "Game2"),
    ("Game,Stage", "Game2,Stage", "Game2"),
    ("Game,Rollback", "Game2,Rollback", "Game2"),
  ] {
    let child = holder(root, held);
    assert_eq!(probe(root, &[1], free), Err(Busy(Installation)));
    assert_eq!(probe(root, &[2], blocked), Err(Busy(Physical)));
    probe(root, &[2], free).unwrap();
    child.release();
    probe(root, &[2], blocked).unwrap();
  }
  assert_eq!(fs::read(root.join("Game/file")).unwrap(), b"original");
}

#[test]
fn renamed_objects_replacements_and_new_slots_still_contend() {
  let dir = home();
  let root = dir.path();
  let before = claims(root, &[2], "New/b").unwrap();
  let child = holder(root, "Game,New/a");
  fs::rename(root.join("Game"), root.join("Moved")).unwrap();
  private::create_dir_all(root.join("Game")).unwrap();
  private::create_dir_all(root.join("New/b")).unwrap();
  for path in ["Moved/Mods", "Game", "New/b"] {
    assert_eq!(probe(root, &[2], path), Err(Busy(Physical)));
  }
  child.release();
  probe(root, &[2], "Moved/Mods,Game,New/b").unwrap();
  assert_eq!(
    admit(root, &[2], "New/b", &before, QUICK).err(),
    Some(Unknown)
  );
}

#[test]
fn hard_links_unknown_overlap_and_link_swaps_fail_closed() {
  let dir = home();
  let root = dir.path();
  let child = holder(root, "Game/file");
  fs::hard_link(root.join("Game/file"), root.join("Alias")).unwrap();
  for path in ["Alias", "Game/file", "../Game", "New/../Game"] {
    assert_eq!(probe(root, &[2], path), Err(Unknown));
  }
  child.release();
  private::write_config(root.join("Plain"), b"not a directory").unwrap();
  assert_eq!(probe(root, &[2], "Plain/child"), Err(Unknown));
  let before = claims(root, &[2], "Stage/new").unwrap();
  fs::rename(root.join("Stage"), root.join("Old")).unwrap();
  #[cfg(target_os = "linux")]
  std::os::unix::fs::symlink("Game2", root.join("Stage")).unwrap();
  #[cfg(windows)]
  {
    use std::os::windows::process::CommandExt;
    assert!(
      Command::new("cmd.exe")
        .args(["/d", "/v:off", "/c"])
        .raw_arg(r#"mklink /J "%LINK_PATH%" "%LINK_TARGET%""#)
        .env("LINK_PATH", root.join("Stage"))
        .env("LINK_TARGET", root.join("Game2"))
        .status()
        .unwrap()
        .success()
    );
  }
  assert_eq!(
    admit(root, &[2], "Stage/new", &before, QUICK).err(),
    Some(Unknown)
  );
  assert!(!root.join("Game2/new").try_exists().unwrap());
  assert_eq!(fs::read(root.join("Alias")).unwrap(), b"original");
}

#[test]
fn reverse_order_threads_and_processes_use_the_same_keys() {
  let dir = home();
  let root = dir.path();
  let forward = claims(root, &[1, 2], "Game,Game2").unwrap();
  let backwards = claims(root, &[2, 1], "Game2,Game").unwrap();
  assert_eq!(forward, backwards);
  let order: Vec<_> = backwards.keys().map(|k| k.0).collect();
  assert_eq!(
    order,
    [
      Installation,
      Installation,
      Physical,
      Physical,
      Physical,
      Physical,
      Configuration
    ]
  );
  assert!(backwards.keys().map(|k| &k.1).take(2).is_sorted());
  let child = holder(root, "Game2,Game");
  assert_eq!(probe(root, &[1, 2], "Game,Game2"), Err(Busy(Installation)));
  assert_eq!(probe(root, &[3], "Game,Game2"), Err(Busy(Physical)));
  assert_eq!(
    acquire(
      root,
      &Claims::from([(key(Configuration), true)]),
      Instant::now() + QUICK
    )
    .err(),
    Some(Busy(Configuration))
  );
  child.release();
  let barrier = std::sync::Barrier::new(2);
  thread::scope(|scope| {
    for (ids, paths) in [([1, 2], "Game,Game2"), ([2, 1], "Game2,Game")] {
      let barrier = &barrier;
      scope.spawn(move || {
        let plan = claims(root, &ids, paths).unwrap();
        barrier.wait();
        let _held = admit(root, &ids, paths, &plan, INITIAL).unwrap();
      });
    }
  });
}

#[test]
fn one_initial_deadline_unwinds_without_stealing() {
  let dir = home();
  let root = dir.path();
  let child = holder(root, "@store");
  let config = acquire(
    root,
    &BTreeMap::from([(key(Configuration), true)]),
    Instant::now() + INITIAL,
  )
  .unwrap();
  let plan = claims(root, &[1], "Game").unwrap();
  thread::scope(|scope| {
    scope.spawn(move || {
      thread::sleep(Duration::from_secs(2));
      drop(config);
    });
    let start = Instant::now();
    assert_eq!(
      admit(root, &[1], "Game", &plan, INITIAL).err(),
      Some(Busy(Store))
    );
    assert!((INITIAL..INITIAL + Duration::from_millis(1500)).contains(&start.elapsed()));
  });
  let _partial = acquire(root, &plan, Instant::now() + QUICK).unwrap();
  assert_eq!(store(root, Instant::now() + QUICK).err(), Some(Busy(Store)));
  child.release();
  let _short = store(root, Instant::now() + QUICK).unwrap();
  transaction(|| {
    assert_eq!(
      store(root, Instant::now() + INITIAL).err(),
      Some(InTransaction)
    )
  });
}

#[test]
fn killed_holder_releases_os_locks_but_two_restarts_keep_intent() {
  let dir = home();
  let root = dir.path();
  let mut child = holder(root, "@intent");
  assert_eq!(probe(root, &[2], "Game"), Err(Busy(Physical)));
  child.0.kill().unwrap();
  assert!(!child.0.wait().unwrap().success());
  let evidence = fs::read(root.join("intent")).unwrap();
  for _ in 0..2 {
    restart(root, "known");
    assert_eq!(fs::read(root.join("intent")).unwrap(), evidence);
  }
  private::write_config(root.join("intent"), b"?").unwrap();
  for _ in 0..2 {
    restart(root, "unknown");
    assert_eq!(fs::read(root.join("intent")).unwrap(), b"?");
  }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Class {
  Installation,
  Physical,
  Configuration,
  Store,
}
use Class::*;

#[derive(Debug, Eq, PartialEq)]
enum Refusal {
  Busy(Class),
  Unknown,
  InTransaction,
  Unresolved,
}
use Refusal::*;

type Result<T> = std::result::Result<T, Refusal>;
type Key = (Class, String);
type Claims = BTreeMap<Key, bool>; // true means exclusive

fn key(class: Class) -> Key {
  (
    class,
    match class {
      Configuration => "config.lock",
      Store => "operations.lock",
      _ => unreachable!(),
    }
    .into(),
  )
}

// shortcut: fixed-width native IDs and short ASCII fixture names only.
// Qualify volume views, case rules and short names before generalising.
fn component(path: &Path) -> Result<Option<(String, bool)>> {
  let mut options = File::options();
  options.read(true);
  #[cfg(target_os = "linux")]
  {
    use rustix::fs::OFlags;
    use std::os::unix::fs::OpenOptionsExt;
    options.custom_flags((OFlags::PATH | OFlags::NOFOLLOW).bits() as i32);
  }
  #[cfg(windows)]
  {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
      FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
  }
  let file = match options.open(path) {
    Ok(file) => file,
    #[cfg(target_os = "linux")]
    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
    #[cfg(windows)]
    Err(e)
      if e.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND as i32) =>
    {
      return Ok(None);
    }
    Err(_) => return Err(Unknown),
  };
  let meta = file.metadata().map_err(|_| Unknown)?;
  #[cfg(target_os = "linux")]
  let (volume, id, links) = {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino(), meta.nlink())
  };
  #[cfg(windows)]
  let (volume, id, links) = {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
      BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns this live handle and info is writable throughout the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
      || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
      return Err(Unknown);
    }
    (
      info.dwVolumeSerialNumber,
      (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
      info.nNumberOfLinks,
    )
  };
  if !(meta.is_dir() || meta.is_file() && links == 1) {
    return Err(Unknown);
  }
  Ok(Some((format!("{volume:016x}{id:016x}"), meta.is_dir())))
}

fn claims(root: &Path, ids: &[u128], paths: &str) -> Result<Claims> {
  let mut plan = Claims::from([(key(Configuration), false)]);
  for &id in ids {
    plan.insert(
      (
        Installation,
        format!("u-{}", uuid::Uuid::from_u128(id).simple()),
      ),
      true,
    );
  }
  let (base, _) = component(root)?.ok_or(Unknown)?;
  for path in paths.split(',') {
    let parts = path.split('/');
    if parts
      .clone()
      .any(|s| s.is_empty() || s.len() > 8 || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
      return Err(Unknown);
    }
    let mut parent = base.clone();
    let mut current = root.to_owned();
    let mut parts = parts.peekable();
    while let Some(name) = parts.next() {
      current.push(name);
      #[cfg(windows)]
      let name = name.to_ascii_uppercase();
      let slot = (Physical, format!("s-{parent}-{name}"));
      let Some((object, directory)) = component(&current)? else {
        plan.insert(slot, true);
        break;
      };
      let leaf = parts.peek().is_none();
      if object[..16] != base[..16] || (!leaf && !directory) {
        return Err(Unknown);
      }
      for k in [slot, (Physical, format!("o-{object}"))] {
        *plan.entry(k).or_default() |= leaf;
      }
      parent = object;
    }
  }
  Ok(plan)
}

struct Guards(Vec<File>);

impl Drop for Guards {
  fn drop(&mut self) {
    while self.0.pop().is_some() {}
  }
}

thread_local! {
  static IN_TRANSACTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Simulated store boundary. The short store guard is already held here.
fn transaction<T>(work: impl FnOnce() -> T) -> T {
  assert!(!IN_TRANSACTION.replace(true));
  let result = work();
  IN_TRANSACTION.set(false);
  result
}

fn acquire(root: &Path, plan: &Claims, deadline: Instant) -> Result<Guards> {
  if IN_TRANSACTION.get() {
    return Err(InTransaction);
  }
  let mut held = Guards(Vec::new());
  for ((class, name), exclusive) in plan {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(target_os = "linux")]
    {
      use std::os::unix::fs::OpenOptionsExt;
      options
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    let file = options
      .open(root.join("locks").join(name))
      .map_err(|_| Unknown)?;
    loop {
      let left = deadline.saturating_duration_since(Instant::now());
      if left.is_zero() {
        return Err(Busy(*class));
      }
      match if *exclusive {
        file.try_lock()
      } else {
        file.try_lock_shared()
      } {
        Ok(()) => break,
        Err(fs::TryLockError::WouldBlock) => thread::sleep(left.min(Duration::from_millis(5))),
        Err(_) => return Err(Unknown),
      }
    }
    held.0.push(file);
  }
  Ok(held)
}

fn store(root: &Path, deadline: Instant) -> Result<Guards> {
  acquire(root, &Claims::from([(key(Store), true)]), deadline)
}

// Simulated persistence. Only the exact synthetic interrupted plan is recognised.
// Replacing its bindings or damaging its record makes the entire scope unknown.
fn intent(plan: &Claims) -> Vec<u8> {
  serde_json::to_vec(
    &plan
      .iter()
      .map(|((_, name), mode)| (name, mode))
      .collect::<Vec<_>>(),
  )
  .unwrap()
}

fn admit(
  root: &Path,
  ids: &[u128],
  paths: &str,
  plan: &Claims,
  budget: Duration,
) -> Result<Guards> {
  let deadline = Instant::now() + budget;
  let held = acquire(root, plan, deadline)?;
  if claims(root, ids, paths)? != *plan {
    return Err(Unknown);
  }
  let _short = store(root, deadline)?;
  transaction(|| match fs::read(root.join("intent")) {
    Ok(bytes) if bytes == b"clear" => Ok(()),
    Err(_) => Err(Unknown),
    Ok(bytes) => {
      let prior = claims(root, &[1], "Game,Backup")?;
      if bytes != intent(&prior) {
        return Err(Unknown);
      }
      if prior
        .iter()
        .any(|(k, write)| plan.get(k).is_some_and(|other| *write || *other))
      {
        return Err(Unresolved);
      }
      Ok(())
    }
  })?;
  Ok(held)
}

fn probe(root: &Path, ids: &[u128], paths: &str) -> Result<()> {
  admit(root, ids, paths, &claims(root, ids, paths)?, QUICK).map(drop)
}

struct Holder(Child);

impl Holder {
  fn release(mut self) {
    self.0.stdin.take();
    assert!(self.0.wait().unwrap().success());
  }
}

impl Drop for Holder {
  fn drop(&mut self) {
    let _ = self.0.kill();
    let _ = self.0.wait();
  }
}

fn process(root: &Path, case: &str) -> Command {
  let mut cmd = Command::new(std::env::current_exe().unwrap());
  cmd
    .args(["--exact", "child_process", "--nocapture"])
    .current_dir(root)
    .env("CHILLMELON_LOCK_CASE", case);
  cmd
}

fn holder(root: &Path, case: &str) -> Holder {
  use std::io::BufRead;
  let mut child = Holder(
    process(root, case)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap(),
  );
  let output = io::BufReader::new(child.0.stdout.as_mut().unwrap());
  assert!(output.lines().any(|line| line.unwrap().ends_with("LOCKED")));
  child
}

fn restart(root: &Path, case: &str) {
  let output = process(root, case).output().unwrap();
  assert!(output.status.success(), "{output:?}");
  assert!(String::from_utf8_lossy(&output.stdout).contains("CHECKED"));
}

#[test]
fn child_process() {
  let Ok(case) = std::env::var("CHILLMELON_LOCK_CASE") else {
    return;
  };
  let root = &std::env::current_dir().unwrap();
  let held = match case.as_str() {
    "known" | "unknown" => {
      // Prove OS release independently, before checking simulated intent.
      let plan = claims(root, &[1], "Game,Backup").unwrap();
      drop(acquire(root, &plan, Instant::now() + QUICK).unwrap());
      if case == "known" {
        for (id, paths) in [(1, "Game2"), (2, "Game/Mods"), (2, "Backup")] {
          assert_eq!(probe(root, &[id], paths), Err(Unresolved));
        }
        probe(root, &[2], "Game2").unwrap();
      } else {
        for paths in ["Game", "Game2", "Stage"] {
          assert_eq!(probe(root, &[2], paths), Err(Unknown));
        }
      }
      println!("CHECKED");
      return;
    }
    "@store" => store(root, Instant::now() + INITIAL).unwrap(),
    _ => {
      let paths = if case == "@intent" {
        "Game,Backup"
      } else {
        &case
      };
      let ids: &[u128] = if case == "Game2,Game" { &[2, 1] } else { &[1] };
      let plan = claims(root, ids, paths).unwrap();
      let held = admit(root, ids, paths, &plan, INITIAL).unwrap();
      if case == "@intent" {
        let _short = store(root, Instant::now() + INITIAL).unwrap();
        transaction(|| private::write_config(root.join("intent"), intent(&plan).as_slice()))
          .unwrap();
      }
      held
    }
  };
  println!("LOCKED");
  io::stdout().flush().unwrap();
  assert_eq!(io::stdin().read(&mut [0]).unwrap(), 0);
  drop(held);
}
