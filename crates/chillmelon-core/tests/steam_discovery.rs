use std::fs;
use std::path::{Path, PathBuf};

use chillmelon_core::{SteamDiscoveryIssue, discover_steam_installations_from};
use tempfile::tempdir;

fn steam_root(path: &Path, libraries: &[&Path]) {
  let apps = path.join("steamapps");
  fs::create_dir_all(&apps).unwrap();
  let mut entries = String::new();
  for (index, library) in libraries.iter().enumerate() {
    let path = library.to_str().unwrap().replace('\\', "\\\\");
    entries.push_str(&format!("\"{index}\" {{ \"path\" \"{path}\" }}\n"));
  }
  fs::write(
    apps.join("libraryfolders.vdf"),
    format!("\"libraryfolders\" {{ {entries} }}"),
  )
  .unwrap();
}

fn library(path: &Path, app_id: u32, install_dir: &str, valid: bool) -> PathBuf {
  let apps = path.join("steamapps");
  fs::create_dir_all(&apps).unwrap();
  fs::write(
    apps.join("appmanifest_661130.acf"),
    format!("\"AppState\" {{ \"appid\" \"{app_id}\" \"installdir\" \"{install_dir}\" }}"),
  )
  .unwrap();
  let game = apps.join("common").join(install_dir);
  if valid {
    fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
    fs::write(game.join("ChilloutVR.exe"), b"fixture").unwrap();
  }
  game
}

#[test]
fn finds_all_valid_installations_and_deduplicates_library_paths() {
  let temp = tempdir().unwrap();
  let root = temp.path().join("steam");
  let first = temp.path().join("library one");
  let second = temp.path().join("library two");
  let first_game = library(&first, 661130, "CVR first", true);
  let second_game = library(&second, 661130, "CVR second", true);
  steam_root(&root, &[&first, &second, &first]);

  let result = discover_steam_installations_from(&[root]);
  assert!(result.issues.is_empty(), "{:?}", result.issues);
  let mut expected = vec![first_game, second_game];
  expected.sort();
  let mut actual = result.installations;
  actual.sort();
  assert_eq!(actual, expected);
}

#[test]
fn reports_empty_libraries_as_no_installations() {
  let temp = tempdir().unwrap();
  let root = temp.path().join("steam");
  steam_root(&root, &[&root]);
  let result = discover_steam_installations_from(&[root]);
  assert!(result.installations.is_empty());
  assert!(result.issues.is_empty(), "{:?}", result.issues);
}

#[test]
fn retains_valid_results_and_reports_invalid_and_unreadable_libraries() {
  let temp = tempdir().unwrap();
  let root = temp.path().join("steam");
  let valid = temp.path().join("valid");
  let invalid = temp.path().join("invalid");
  let missing = temp.path().join("missing");
  let expected = library(&valid, 661130, "Game", true);
  let invalid_game = library(&invalid, 661130, "Missing game", false);
  steam_root(&root, &[&valid, &invalid, &missing]);

  let result = discover_steam_installations_from(&[root]);
  assert_eq!(result.installations, vec![expected]);
  assert_eq!(result.issues.len(), 2);
  assert!(result.issues.iter().any(|issue| matches!(
    issue, SteamDiscoveryIssue::InvalidInstallation { path, .. } if path == &invalid_game
  )));
  assert!(result.issues.iter().any(|issue| matches!(
    issue, SteamDiscoveryIssue::Steam { path, .. } if path == &missing
  )));
}

#[test]
fn scans_multiple_steam_roots_even_when_one_is_invalid() {
  let temp = tempdir().unwrap();
  let first = temp.path().join("first");
  let second = temp.path().join("second");
  let missing = temp.path().join("missing");
  let first_game = library(&first, 661130, "Game one", true);
  let second_game = library(&second, 661130, "Game two", true);
  steam_root(&first, &[&first]);
  steam_root(&second, &[&second]);

  let result = discover_steam_installations_from(&[missing.clone(), first, second]);
  let mut expected = vec![first_game, second_game];
  expected.sort();
  let mut installations = result.installations;
  installations.sort();
  assert_eq!(installations, expected);
  assert!(matches!(
    result.issues.as_slice(),
    [SteamDiscoveryIssue::Steam { path, .. }] if path == &missing
  ));
}

#[cfg(unix)]
#[test]
fn deduplicates_symlinked_library_paths() {
  use std::os::unix::fs::symlink;

  let temp = tempdir().unwrap();
  let root = temp.path().join("steam");
  let actual = temp.path().join("library");
  let alias = temp.path().join("alias");
  let game = library(&actual, 661130, "Game", true);
  symlink(&actual, &alias).unwrap();
  steam_root(&root, &[&actual, &alias]);

  let result = discover_steam_installations_from(&[root]);
  assert!(result.issues.is_empty(), "{:?}", result.issues);
  assert_eq!(result.installations.len(), 1);
  assert_eq!(fs::canonicalize(&result.installations[0]).unwrap(), game);
}

#[test]
fn reports_malformed_steam_metadata_without_treating_it_as_not_found() {
  let temp = tempdir().unwrap();
  let root = temp.path().join("steam");
  steam_root(&root, &[&root]);
  fs::write(
    root.join("steamapps/libraryfolders.vdf"),
    "\"libraryfolders\" {",
  )
  .unwrap();
  let result = discover_steam_installations_from(std::slice::from_ref(&root));
  assert!(result.installations.is_empty());
  assert!(matches!(
    result.issues.as_slice(),
    [SteamDiscoveryIssue::Steam { .. }]
  ));

  steam_root(&root, &[&root]);
  fs::write(
    root.join("steamapps/appmanifest_661130.acf"),
    "not a manifest",
  )
  .unwrap();
  let result = discover_steam_installations_from(&[root]);
  assert!(result.installations.is_empty());
  assert!(matches!(
    result.issues.as_slice(),
    [SteamDiscoveryIssue::Steam { .. }]
  ));
}

#[cfg(unix)]
#[test]
fn reports_inaccessible_library_without_losing_other_results() {
  use std::os::unix::fs::PermissionsExt;

  let temp = tempdir().unwrap();
  let root = temp.path().join("steam");
  let valid = temp.path().join("valid");
  let restricted = temp.path().join("restricted");
  let expected = library(&valid, 661130, "Game", true);
  fs::create_dir_all(restricted.join("steamapps")).unwrap();
  steam_root(&root, &[&valid, &restricted]);
  fs::set_permissions(
    restricted.join("steamapps"),
    fs::Permissions::from_mode(0o000),
  )
  .unwrap();
  let probe = fs::read_dir(restricted.join("steamapps"));
  let result = discover_steam_installations_from(&[root]);
  fs::set_permissions(
    restricted.join("steamapps"),
    fs::Permissions::from_mode(0o700),
  )
  .unwrap();

  match probe {
    Ok(_) => eprintln!("permission check skipped: current user can bypass directory permissions"),
    Err(error) => {
      assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
      assert_eq!(result.installations, vec![expected]);
      assert!(matches!(
        result.issues.as_slice(),
        [SteamDiscoveryIssue::Steam { path, .. }] if path == &restricted
      ));
    }
  }
}

#[test]
fn rejects_mismatched_app_ids_and_unsafe_install_directory_names() {
  let temp = tempdir().unwrap();
  let root = temp.path().join("steam");
  let wrong_id = temp.path().join("wrong-id");
  let traversal = temp.path().join("traversal");
  library(&wrong_id, 42, "Game", true);
  library(&traversal, 661130, "../outside", false);
  steam_root(&root, &[&wrong_id, &traversal]);
  let result = discover_steam_installations_from(&[root]);
  assert!(result.installations.is_empty());
  assert_eq!(result.issues.len(), 2);
  assert!(
    result
      .issues
      .iter()
      .all(|issue| matches!(issue, SteamDiscoveryIssue::InvalidManifest { .. }))
  );
}
