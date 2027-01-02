use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{
  FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
  FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
};

pub(crate) fn hold_storage_ancestors(path: &Path) -> io::Result<Vec<File>> {
  hold_checked_ancestors(path, |_, _| Ok(()))
}

pub(crate) fn hold_checked_ancestors(
  path: &Path,
  check: impl Fn(&File, &Path) -> io::Result<()>,
) -> io::Result<Vec<File>> {
  if !path.is_absolute() {
    return Err(io::Error::new(
      io::ErrorKind::InvalidInput,
      "storage path must be absolute",
    ));
  }
  let mut current = PathBuf::new();
  let mut handles = Vec::new();
  for component in path.components() {
    match component {
      Component::Prefix(prefix) => current.push(prefix.as_os_str()),
      Component::RootDir | Component::Normal(_) => {
        current.push(component.as_os_str());
        let handle = OpenOptions::new()
          .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL)
          .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
          .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
          .open(&current)?;
        let metadata = handle.metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
          return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
              "storage path component {} is not a real directory",
              current.display()
            ),
          ));
        }
        check(&handle, &current)?;
        handles.push(handle);
      }
      Component::CurDir => {}
      Component::ParentDir => {
        return Err(io::Error::new(
          io::ErrorKind::InvalidInput,
          "storage path must not contain parent traversal",
        ));
      }
    }
  }
  Ok(handles)
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::os::windows::process::CommandExt;
  use std::process::Command;
  use std::sync::{Arc, Barrier};
  use std::thread;

  use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};

  use super::*;

  #[test]
  fn held_ancestor_handles_prevent_directory_renaming() {
    let parent = tempfile::tempdir().unwrap();
    let home = parent.path().join("home");
    let directory = home.join(".chillmelon");
    fs::create_dir_all(&directory).unwrap();
    let replacement = parent.path().join("moved");
    fs::rename(&home, &replacement).unwrap();
    fs::rename(&replacement, &home).unwrap();
    let guard = hold_storage_ancestors(&directory).unwrap();
    assert!(fs::rename(&home, &replacement).is_err());
    drop(guard);
    fs::rename(&home, &replacement).unwrap();
  }

  #[test]
  fn held_ancestors_block_concurrent_replacement() {
    let parent = tempfile::tempdir().unwrap();
    let home = parent.path().join("home");
    let directory = home.join(".chillmelon");
    let moved = parent.path().join("moved");
    fs::create_dir_all(&directory).unwrap();
    let guard = hold_storage_ancestors(&directory).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let worker_barrier = Arc::clone(&barrier);
    let worker_home = home.clone();
    let worker_moved = moved.clone();
    let worker = thread::spawn(move || {
      worker_barrier.wait();
      for _ in 0..20 {
        let error = fs::rename(&worker_home, &worker_moved).unwrap_err();
        assert!(
          matches!(error.raw_os_error(), Some(code) if code == ERROR_SHARING_VIOLATION as i32
            || code == ERROR_ACCESS_DENIED as i32),
          "unexpected rename failure: {error}"
        );
      }
    });
    barrier.wait();
    worker.join().unwrap();
    assert!(directory.is_dir());
    assert!(!moved.exists());
    drop(guard);
    fs::rename(&home, &moved).unwrap();
  }

  #[test]
  fn rejects_junction_ancestors_and_application_directories() {
    let parent = tempfile::tempdir().unwrap();
    let actual = parent.path().join("actual");
    let directory = actual.join(".chillmelon");
    fs::create_dir_all(&directory).unwrap();
    let sentinel = directory.join("sentinel");
    fs::write(&sentinel, b"preserve").unwrap();
    let alias = parent.path().join("alias");
    let output = Command::new("cmd.exe")
      .args(["/d", "/c"])
      .raw_arg("mklink /J \"%CHILLMELON_TEST_LINK%\" \"%CHILLMELON_TEST_TARGET%\"")
      .env("CHILLMELON_TEST_LINK", &alias)
      .env("CHILLMELON_TEST_TARGET", &actual)
      .output()
      .unwrap();
    assert!(
      output.status.success(),
      "cannot create junction: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let error = hold_storage_ancestors(&alias.join(".chillmelon")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);

    let other_home = parent.path().join("other");
    fs::create_dir(&other_home).unwrap();
    let output = Command::new("cmd.exe")
      .args(["/d", "/c"])
      .raw_arg("mklink /J \"%CHILLMELON_TEST_LINK%\" \"%CHILLMELON_TEST_TARGET%\"")
      .env("CHILLMELON_TEST_LINK", other_home.join(".chillmelon"))
      .env("CHILLMELON_TEST_TARGET", &directory)
      .output()
      .unwrap();
    assert!(
      output.status.success(),
      "cannot create junction: {}",
      String::from_utf8_lossy(&output.stderr)
    );
    let error = hold_storage_ancestors(&other_home.join(".chillmelon")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(sentinel).unwrap(), b"preserve");
  }

  #[test]
  fn rejects_parent_traversal() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("..").join("other");
    let error = hold_storage_ancestors(&path).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
  }
}
