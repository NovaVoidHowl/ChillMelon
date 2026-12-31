//! Fixture contract for "From names to keys" in resource-identity-and-locking.md.
//! Only Disjoint permits parallel work. No runtime resolver or locks yet.
//! Linux only: one private, static, case-sensitive tree. Mount views, casefold,
//! inode reuse and concurrent replacement remain unqualified. Windows still
//! needs native volume/file IDs, reparse, DACL, case and short-name tests.
#![cfg(target_os = "linux")]

#[path = "../../../tests/private.rs"]
pub mod private;

use std::fs;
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
  symlink("Game", root.join("alias")).unwrap();
  symlink("absent", root.join("broken")).unwrap();
  assert_eq!(
    fs::canonicalize(root.join("alias")).unwrap(),
    root.join("Game").canonicalize().unwrap()
  );
  assert_eq!(fs::metadata(root.join("copy")).unwrap().nlink(), 2);
  let game = observe(root, "Game");
  for name in ["alias", "alias/new", "broken/new", "copy", "Game/file"] {
    assert_eq!(compare(&observe(root, name), &game), Unsupported, "{name}");
  }
}

// A snapshot of fixture evidence only. Handles need not survive the deliberate
// rename here: the original directory stays live under its new name.
type Object = (u64, u64);

#[derive(PartialEq)]
enum Key<'a> {
  Object(Object),
  Slot(Object, &'a str),
}

type Snapshot<'a> = Result<Vec<(Key<'a>, bool)>, Outcome>;

fn observe<'a>(root: &Path, relative: &'a str) -> Snapshot<'a> {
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
    let slot = Key::Slot((dir.dev(), dir.ino()), name);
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
