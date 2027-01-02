//! Fixture contract for "From names to keys" in resource-identity-and-locking.md.
//! Only Disjoint permits parallel work. No runtime resolver or locks yet.
//! One static private tree. Linux assumes case-sensitive names. Windows assumes
//! local NTFS and short ASCII fixture names. No proof for mount or drive views,
//! DACLs, general case or 8.3 aliases, ID reuse or concurrent replacement.
#![cfg(any(target_os = "linux", windows))]

#[path = "../../../tests/private.rs"]
pub mod private;

use std::fs;
#[cfg(target_os = "linux")]
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::Path;

use Outcome::*;

#[derive(Debug, PartialEq)]
enum Outcome {
  Conflict,
  Disjoint,
  Unsupported,
  Unknown,
}

#[test]
fn existing_and_absent_roots() {
  let home = private::tempdir().unwrap();
  let root = home.path();
  private::create_dir_all(root.join("Game/Mods/A")).unwrap();
  private::create_dir_all(root.join("Game/Mods/B")).unwrap();
  private::create_dir_all(root.join("Game2/Mods")).unwrap();
  private::write_config(root.join("archive"), b"original").unwrap();

  for (a, b, expected) in [
    ("Game", "Game", Conflict),
    ("archive", "archive", Conflict),
    ("Game", "Game/Mods/A", Conflict),
    ("Game", "Game2", Disjoint),
    ("Game/Mods/A", "Game/Mods/B", Disjoint),
    ("Game", "Game/Stage/new", Conflict),
    ("Game/Stage/a", "Game/Stage/b", Conflict),
    ("Game/Stage/a", "Game/Stage2/a", Disjoint),
    ("Game/Stage/a", "Game2/Stage/a", Disjoint),
    ("Game/Mods/A/new", "Game/Mods/B/new", Disjoint),
    ("Game/../Game2", "Game", Unsupported),
    ("missing/../Game", "Game2", Unsupported),
    ("archive/child", "Game", Unknown),
    #[cfg(windows)]
    ("Game/Stage/a", "Game/stage/b", Conflict),
  ] {
    let left = observe(root, a);
    let right = observe(root, b);
    assert_eq!(compare(&left, &right), expected, "{a} vs {b}");
    assert_eq!(compare(&right, &left), expected, "{b} vs {a}");
  }
  assert!(!root.join("Game/Stage").try_exists().unwrap());
  assert_eq!(fs::read(root.join("archive")).unwrap(), b"original");
}

#[test]
fn first_absent_slot_survives_creation() {
  let home = private::tempdir().unwrap();
  let root = home.path();
  let before = observe(root, "Stage/a");
  private::create_dir_all(root.join("Stage/b")).unwrap();
  let after = observe(root, "Stage/b");
  assert_eq!(compare(&before, &after), Conflict);
  assert_eq!(compare(&observe(root, "Stage/a"), &after), Disjoint);
}

#[test]
fn moving_a_tree_preserves_object_contention_and_replacing_it_preserves_slot_contention() {
  let home = private::tempdir().unwrap();
  let root = home.path();
  private::create_dir_all(root.join("Game/Mods")).unwrap();
  let original = observe(root, "Game");
  fs::rename(root.join("Game"), root.join("Moved")).unwrap();
  private::create_dir_all(root.join("Game")).unwrap();
  let moved = observe(root, "Moved/Mods");
  let replacement = observe(root, "Game");
  assert_eq!(compare(&original, &moved), Conflict);
  assert_eq!(compare(&original, &replacement), Conflict);
  assert_eq!(compare(&replacement, &moved), Disjoint);
}

#[test]
fn aliases_and_dangling_links_are_never_free_slots() {
  let home = private::tempdir().unwrap();
  let root = home.path();
  private::create_dir_all(root.join("Game")).unwrap();
  private::write_config(root.join("Game/file"), b"saved").unwrap();
  fs::hard_link(root.join("Game/file"), root.join("copy")).unwrap();
  #[cfg(target_os = "linux")]
  {
    symlink("Game", root.join("alias")).unwrap();
    symlink("absent", root.join("broken")).unwrap();
    assert_eq!(fs::metadata(root.join("copy")).unwrap().nlink(), 2);
  }
  #[cfg(windows)]
  {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    for (link, target) in [("alias", "Game"), ("broken", "absent")] {
      assert!(
        Command::new("cmd.exe")
          .args(["/d", "/v:off", "/c"])
          .raw_arg("mklink /J \"%TEST_LINK%\" \"%TEST_TARGET%\"")
          .env("TEST_LINK", root.join(link))
          .env("TEST_TARGET", root.join(target))
          .status()
          .unwrap()
          .success()
      );
    }
    let (copy, links) = identity(&fs::File::open(root.join("copy")).unwrap()).unwrap();
    assert_eq!(links, 2);
    let original = fs::File::open(root.join("Game/file")).unwrap();
    assert_eq!(copy, identity(&original).unwrap().0);
  }
  assert_eq!(
    fs::canonicalize(root.join("alias")).unwrap(),
    root.join("Game").canonicalize().unwrap()
  );
  let game = observe(root, "Game");
  for name in ["alias", "alias/new", "broken/new", "copy", "Game/file"] {
    assert_eq!(compare(&observe(root, name), &game), Unsupported, "{name}");
  }
}

#[cfg(windows)]
#[test]
fn missing_leaf_and_missing_ancestor_are_distinct() {
  use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};

  let home = private::tempdir().unwrap();
  let root = home.path();
  private::create_dir_all(root.join("Game")).unwrap();
  let open = fixture_options();

  for (parent, relative) in [
    (root.to_owned(), "Stage/a"),
    (root.join("Game"), "Game/Stage/new"),
  ] {
    // The walk opens Stage under a known parent and stops there. A single
    // open of the full path cannot prove which ancestor is missing.
    let (id, _) = identity(&open.open(&parent).unwrap()).unwrap();
    let leaf = open.open(parent.join("Stage")).unwrap_err();
    assert_eq!(leaf.raw_os_error(), Some(ERROR_FILE_NOT_FOUND as i32));
    let keys = observe(root, relative).unwrap();
    assert!(
      matches!(keys.last(), Some((Key::Slot(owner, name), true)) if *owner == id && name == "STAGE")
    );

    let ancestor = open.open(root.join(relative)).unwrap_err();
    assert_eq!(ancestor.raw_os_error(), Some(ERROR_PATH_NOT_FOUND as i32));
    assert!(matches!(
      classify_component_open(Err(ancestor)),
      Err(Unknown)
    ));
  }
}

#[cfg(windows)]
#[test]
fn access_and_sharing_errors_are_not_absence() {
  use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};

  for code in [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION] {
    let error = std::io::Error::from_raw_os_error(code as i32);
    assert!(matches!(classify_component_open(Err(error)), Err(Unknown)));
  }
}

#[cfg(windows)]
#[test]
fn sharing_violation_is_not_absence() {
  use std::os::windows::fs::OpenOptionsExt;

  let home = private::tempdir().unwrap();
  let root = home.path();
  let path = root.join("archive");
  private::write_config(&path, b"saved").unwrap();
  let held = fs::OpenOptions::new()
    .read(true)
    .share_mode(0)
    .open(path)
    .unwrap();
  let other = observe(root, "other");
  assert_eq!(compare(&observe(root, "archive"), &other), Unknown);
  drop(held);
  assert_eq!(compare(&observe(root, "archive"), &other), Disjoint);
}

// A snapshot of fixture evidence only. Handles need not survive the deliberate
// rename here: the original directory stays live under its new name.
type Object = (u64, u64);

#[derive(PartialEq)]
enum Key {
  Object(Object),
  Slot(Object, String),
}

type Snapshot = Result<Vec<(Key, bool)>, Outcome>;

#[cfg(target_os = "linux")]
fn observe(root: &Path, relative: &str) -> Snapshot {
  use rustix::fs::{Mode, OFlags, openat};
  use rustix::io::Errno;

  let mut parent = fs::File::open(root).map_err(|_| Unknown)?;
  let mut keys = Vec::new();
  let parts = relative.split('/');
  if parts.clone().any(|name| matches!(name, "" | "." | "..")) {
    return Err(Unsupported);
  }
  let mut parts = parts.peekable();
  while let Some(name) = parts.next() {
    let dir = parent.metadata().map_err(|_| Unknown)?;
    let slot = Key::Slot((dir.dev(), dir.ino()), name.to_owned());
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    parent = match openat(&parent, name, flags, Mode::empty()) {
      Ok(fd) => fd.into(),
      Err(Errno::NOENT) => {
        keys.push((slot, true));
        break;
      }
      Err(_) => return Err(Unknown),
    };
    let meta = parent.metadata().map_err(|_| Unknown)?;
    if meta.dev() != dir.dev() || !(meta.is_dir() || meta.is_file() && meta.nlink() == 1) {
      return Err(Unsupported);
    }
    let exclusive = parts.peek().is_none();
    keys.push((slot, exclusive));
    keys.push((Key::Object((meta.dev(), meta.ino())), exclusive));
  }
  Ok(keys)
}

#[cfg(windows)]
fn identity(file: &fs::File) -> Result<(Object, u32), Outcome> {
  use std::os::windows::io::AsRawHandle;
  use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
  };

  let mut info = BY_HANDLE_FILE_INFORMATION::default();
  // SAFETY: file owns the live handle and info is writable for the whole call.
  if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
    return Err(Unknown);
  }
  let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
  let object = (info.dwVolumeSerialNumber.into(), index);
  Ok((object, info.nNumberOfLinks))
}

#[cfg(windows)]
fn fixture_options() -> fs::OpenOptions {
  use std::os::windows::fs::OpenOptionsExt;
  use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
  };

  let mut open = fs::OpenOptions::new();
  open
    .read(true)
    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
  open
}

#[cfg(windows)]
fn classify_component_open(result: std::io::Result<fs::File>) -> Result<Option<fs::File>, Outcome> {
  use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;

  match result {
    Ok(file) => Ok(Some(file)),
    Err(error) if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => Ok(None),
    Err(_) => Err(Unknown),
  }
}

#[cfg(windows)]
fn observe(root: &Path, relative: &str) -> Snapshot {
  use std::os::windows::fs::MetadataExt;
  use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

  let parts = relative.split('/');
  if parts.clone().any(|name| {
    name.is_empty() || name.len() > 8 || !name.bytes().all(|b| b.is_ascii_alphanumeric())
  }) {
    return Err(Unsupported);
  }
  let open = fixture_options();
  let mut path = root.to_owned();
  let (mut parent, _) = identity(&open.open(root).map_err(|_| Unknown)?)?;
  let mut keys = Vec::new();
  let mut parts = parts.peekable();
  while let Some(name) = parts.next() {
    let slot = Key::Slot(parent, name.to_ascii_uppercase());
    path.push(name);
    let Some(file) = classify_component_open(open.open(&path))? else {
      keys.push((slot, true));
      break;
    };
    let meta = file.metadata().map_err(|_| Unknown)?;
    let (object, links) = identity(&file)?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
      || object.0 != parent.0
      || !(meta.is_dir() || meta.is_file() && links == 1)
    {
      return Err(Unsupported);
    }
    let exclusive = parts.peek().is_none();
    if !exclusive && !meta.is_dir() {
      return Err(Unknown);
    }
    keys.push((slot, exclusive));
    keys.push((Key::Object(object), exclusive));
    parent = object;
  }
  Ok(keys)
}

fn compare(left: &Snapshot, right: &Snapshot) -> Outcome {
  let (a, b) = match (left, right) {
    (Err(Unsupported), _) | (_, Err(Unsupported)) => return Unsupported,
    (Ok(a), Ok(b)) => (a, b),
    _ => return Unknown,
  };
  for (key, exclusive) in a {
    if b
      .iter()
      .any(|(other, writer)| key == other && (*exclusive || *writer))
    {
      return Conflict;
    }
  }
  Disjoint
}
