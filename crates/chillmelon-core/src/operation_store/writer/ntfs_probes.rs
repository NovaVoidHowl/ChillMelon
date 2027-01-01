//! Windows qualification only. A successful call never upgrades FilesOnly.
use super::*;
use std::cell::Cell;
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
use windows_sys::Win32::Storage::FileSystem::{
  FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING,
  MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

type Observer = fn(&str, &str) -> io::Result<()>;
thread_local! {
  static OBSERVE: Cell<Option<Observer>> = const { Cell::new(None) };
}

pub(super) fn boundary(text: &[u8], point: &str) -> io::Result<()> {
  let kind = if text.starts_with(b"acknowledged ") {
    "receipt"
  } else if text.starts_with(b"complete ") {
    "complete"
  } else {
    "pending"
  };
  OBSERVE.get().map_or(Ok(()), |observe| observe(kind, point))
}

#[test]
fn real_writer_blocks_after_sync_or_close_uncertainty() {
  for (receipt, close) in [(false, false), (false, true), (true, false), (true, true)] {
    let mut w = Writer::new().unwrap();
    if receipt {
      assert_eq!(w.append(1, 10, None).unwrap(), SyncScope::FilesOnly);
    }
    // Close errors model a lost result after releasing the handle.
    let fail: Observer = match (receipt, close) {
      (false, false) => |k, p| inject(k == "complete" && p == "before"),
      (false, true) => |k, p| inject(k == "complete" && p == "closed"),
      (true, false) => |k, p| inject(k == "receipt" && p == "before"),
      (true, true) => |k, p| inject(k == "receipt" && p == "closed"),
    };
    OBSERVE.set(Some(fail));
    let result = if receipt {
      w.acknowledge()
    } else {
      w.append(1, 10, None).map(drop)
    };
    OBSERVE.set(None);
    assert!(result.unwrap_err().to_string().contains("injected"));
    let bytes = fs::read(w.witness()).unwrap();
    assert!(w.append(2, 20, None).is_err());
    assert!(w.acknowledge().is_err());
    assert_eq!(fs::read(w.witness()).unwrap(), bytes);
    // A written receipt can already match on disk despite a lost reply.
    let home = w.into_home();
    for _ in 0..2 {
      assert_eq!(
        Writer::reopen(&home.path().join(".chillmelon")).is_ok(),
        receipt
      );
    }
  }
}

fn inject(fail: bool) -> io::Result<()> {
  if fail {
    Err(io::Error::other("injected"))
  } else {
    Ok(())
  }
}

#[derive(Clone, Copy)]
enum Arm {
  Files,
  WriteThrough,
  Parent,
}

fn flush_parent(dir: &Path, writable: bool) -> Result<(), OperationStoreError> {
  let file = fs::OpenOptions::new()
    .read(true)
    .write(writable)
    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
    .open(dir)
    .map_err(|e| io_error("open parent", dir, e))?;
  let flushed = file
    .sync_all()
    .map_err(|e| io_error("flush parent", dir, e));
  let closed = close_file(file, dir);
  flushed.and(closed)
}

// Only controlled synthetic names. Retain a delete-sharing handle across the
// move to compare file IDs. The real writer deliberately denies delete sharing.
fn probe(dir: &Path, existing: bool, arm: Arm) -> Result<SyncScope, OperationStoreError> {
  let stage = dir.join("stage");
  let target = dir.join(if existing { "old" } else { "fresh" });
  let held = fs::OpenOptions::new()
    .read(true)
    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
    .open(&stage)
    .map_err(|e| io_error("hold stage", &stage, e))?;
  let checked = private_file(&stage)?;
  same_file(&held, &checked, &stage)?;
  let sync = |file: fs::File, path: &Path| {
    let flushed = file.sync_all().map_err(|e| io_error("flush file", path, e));
    flushed.and(close_file(file, path))
  };
  sync(checked, &stage)?;
  if existing {
    sync(private_file(&target)?, &target)?;
  }
  let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
  let mut flags = if existing {
    MOVEFILE_REPLACE_EXISTING
  } else {
    0
  };
  if matches!(arm, Arm::WriteThrough) {
    flags |= MOVEFILE_WRITE_THROUGH;
  }
  // SAFETY: both terminated paths live for the entire synchronous call.
  if unsafe { MoveFileExW(wide(&stage).as_ptr(), wide(&target).as_ptr(), flags) } == 0 {
    return Err(io_error("move stage", &target, io::Error::last_os_error()));
  }
  if matches!(arm, Arm::Parent) {
    flush_parent(dir, true)?;
  }
  let named = private_file(&target)?;
  same_file(&held, &named, &target)?;
  close_file(named, &target)?;
  close_file(held, &stage)?;
  Ok(SyncScope::FilesOnly)
}

#[test]
fn first_publication_and_replacement_keep_stage_identity() {
  for existing in [false, true] {
    for arm in [Arm::Files, Arm::WriteThrough, Arm::Parent] {
      let w = Writer::new().unwrap();
      let d = &w.directory;
      fs::write(d.join("stage"), b"two").unwrap();
      if existing {
        fs::write(d.join("old"), b"one").unwrap();
      }
      assert_eq!(probe(d, existing, arm).unwrap(), SyncScope::FilesOnly);
      assert!(!d.join("stage").try_exists().unwrap());
      assert_eq!(
        fs::read(d.join(if existing { "old" } else { "fresh" })).unwrap(),
        b"two"
      );
    }
  }
}

#[test]
fn denial_sharing_collision_and_links_stop_publication() {
  let w = Writer::new().unwrap();
  let d = &w.directory;
  let stage = d.join("stage");
  let old = d.join("old");
  let fresh = d.join("fresh");
  fs::write(&stage, b"two").unwrap();
  fs::write(&old, b"one").unwrap();
  fs::write(&fresh, b"other").unwrap();
  assert!(
    matches!(flush_parent(d, false), Err(OperationStoreError::Io { source, .. })
    if source.raw_os_error() == Some(5))
  );
  let exclusive = fs::OpenOptions::new()
    .read(true)
    .share_mode(0)
    .open(&stage)
    .unwrap();
  assert!(
    matches!(probe(d, true, Arm::Files), Err(OperationStoreError::Io { source, .. })
    if source.raw_os_error() == Some(32))
  );
  close_file(exclusive, &stage).unwrap();
  let guard = private_file(&old).unwrap();
  let failure = probe(d, true, Arm::Files).unwrap_err();
  eprintln!("held destination: {failure}");
  assert!(
    matches!(failure, OperationStoreError::Io { action: "move stage", source, .. }
    if matches!(source.raw_os_error(), Some(5 | 32)))
  );
  close_file(guard, &old).unwrap();
  assert!(
    matches!(probe(d, false, Arm::WriteThrough), Err(OperationStoreError::Io { source, .. })
    if matches!(source.raw_os_error(), Some(80 | 183)))
  );
  fs::hard_link(&stage, d.join("alias")).unwrap();
  assert!(probe(d, true, Arm::Parent).is_err());
  assert_eq!(fs::read(stage).unwrap(), b"two");
  assert_eq!(fs::read(old).unwrap(), b"one");
  assert_eq!(fs::read(fresh).unwrap(), b"other");
}
