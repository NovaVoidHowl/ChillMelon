use std::fs;

use chillmelon_core::{GameDirectoryError, validate_game_directory};
use tempfile::tempdir;

#[test]
fn accepts_a_valid_game_directory_without_modifying_it() {
  let directory = tempdir().unwrap();
  let executable = directory.path().join("ChilloutVR.exe");
  let data = directory.path().join("ChilloutVR_Data");
  fs::write(&executable, b"fixture").unwrap();
  fs::create_dir(&data).unwrap();

  validate_game_directory(directory.path()).unwrap();

  assert_eq!(fs::read(&executable).unwrap(), b"fixture");
  assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn reports_missing_directory_and_required_components() {
  let directory = tempdir().unwrap();
  let missing_directory = directory.path().join("missing");
  assert!(matches!(
    validate_game_directory(&missing_directory),
    Err(GameDirectoryError::Missing { path }) if path == missing_directory
  ));
  let executable = directory.path().join("ChilloutVR.exe");
  assert!(matches!(
    validate_game_directory(directory.path()),
    Err(GameDirectoryError::Missing { path }) if path == executable
  ));
  fs::write(&executable, b"fixture").unwrap();
  let data = directory.path().join("ChilloutVR_Data");
  assert!(matches!(
    validate_game_directory(directory.path()),
    Err(GameDirectoryError::Missing { path }) if path == data
  ));
}

#[test]
fn rejects_components_of_the_wrong_type() {
  let directory = tempdir().unwrap();
  let executable = directory.path().join("ChilloutVR.exe");
  let data = directory.path().join("ChilloutVR_Data");
  fs::create_dir(&executable).unwrap();
  assert!(matches!(
    validate_game_directory(directory.path()),
    Err(GameDirectoryError::InvalidType { path, .. }) if path == executable
  ));
  fs::remove_dir(&executable).unwrap();
  fs::write(&executable, b"fixture").unwrap();
  fs::write(&data, b"not a directory").unwrap();
  assert!(matches!(
    validate_game_directory(directory.path()),
    Err(GameDirectoryError::InvalidType { path, .. }) if path == data
  ));
  assert!(matches!(
    validate_game_directory(&executable),
    Err(GameDirectoryError::InvalidType { path, .. }) if path == executable
  ));
}

#[cfg(unix)]
#[test]
fn reports_inaccessible_directory_as_an_io_error() {
  use std::os::unix::fs::PermissionsExt;

  let parent = tempdir().unwrap();
  let directory = parent.path().join("restricted");
  fs::create_dir(&directory).unwrap();
  fs::set_permissions(&directory, fs::Permissions::from_mode(0o000)).unwrap();
  let probe = fs::metadata(directory.join("ChilloutVR.exe"));
  let result = validate_game_directory(&directory);
  fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();

  let probe_error = probe.unwrap_err();
  if probe_error.kind() == std::io::ErrorKind::NotFound {
    eprintln!("permission check skipped: current user can bypass directory permissions");
    return;
  }
  assert_eq!(probe_error.kind(), std::io::ErrorKind::PermissionDenied);
  assert!(matches!(
    result,
    Err(GameDirectoryError::Io { path, source })
      if path == directory.join("ChilloutVR.exe") && source.kind() == std::io::ErrorKind::PermissionDenied
  ));
}
