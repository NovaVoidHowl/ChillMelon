use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{
  FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
  FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

pub(crate) fn hold_storage_ancestors(path: &Path) -> io::Result<Vec<File>> {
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
          .access_mode(FILE_READ_ATTRIBUTES)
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
  fn rejects_parent_traversal() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("..").join("other");
    let error = hold_storage_ancestors(&path).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
  }
}
