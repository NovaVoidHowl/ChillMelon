use std::fs;

use chillmelon_core::{ConfigurationError, load_configuration};
#[cfg(not(unix))]
use tempfile::tempdir;

#[cfg(unix)]
fn tempdir() -> std::io::Result<tempfile::TempDir> {
  use std::os::unix::fs::PermissionsExt;
  tempfile::Builder::new()
    .permissions(fs::Permissions::from_mode(0o700))
    .tempdir()
}

#[test]
fn relative_configuration_uses_the_original_home() {
  if std::env::var_os("CM_RELATIVE_CHILD").is_none() {
    let home = tempdir().unwrap();
    assert!(
      std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "relative_configuration_uses_the_original_home"])
        .current_dir(home.path())
        .env("CM_RELATIVE_CHILD", "1")
        .status()
        .unwrap()
        .success()
    );
    return;
  }
  use chillmelon_core::ConfigurationStore;
  #[cfg(unix)]
  {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create("nested").unwrap();
  }
  #[cfg(not(unix))]
  fs::create_dir("nested").unwrap();
  let dot = ConfigurationStore::from_home(".");
  let nested = ConfigurationStore::from_home("nested");
  std::env::set_current_dir("nested").unwrap();
  dot.setup().unwrap();
  nested.setup().unwrap();
  dot.load().unwrap();
  nested.snapshot().unwrap();
  load_configuration("./.chillmelon/config.yaml").unwrap();
  assert!(matches!(ConfigurationStore::from_home("missing/..").load(),
    Err(chillmelon_core::ConfigurationStoreError::Configuration(ConfigurationError::Io { source, .. }))
      if source.kind() == std::io::ErrorKind::InvalidInput));
}

#[test]
fn rejects_parent_traversal_before_resolving_a_missing_component() {
  assert!(
    matches!(load_configuration("missing/../.chillmelon/config.yaml"),
    Err(ConfigurationError::Io { source, .. }) if source.kind() == std::io::ErrorKind::InvalidInput)
  );
}

#[test]
fn direct_load_rejects_extra_links() {
  let home = tempdir().unwrap();
  chillmelon_core::ConfigurationStore::from_home(home.path())
    .setup()
    .unwrap();
  let path = home.path().join(".chillmelon/config.yaml");
  fs::hard_link(&path, home.path().join("extra")).unwrap();
  assert!(matches!(
    load_configuration(&path),
    Err(ConfigurationError::Io { .. })
  ));
  #[cfg(unix)]
  {
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(home.path().join("extra"), &path).unwrap();
    assert!(matches!(
      load_configuration(path),
      Err(ConfigurationError::Io { .. })
    ));
  }
}

#[cfg(target_os = "linux")]
#[test]
fn direct_load_rejects_writable_file_or_parent() {
  use std::os::unix::fs::PermissionsExt;
  for name in ["config.yaml", ""] {
    let dir = tempdir().unwrap();
    let path = dir.path().join("config.yaml");
    fs::write(&path, configuration("one", "two", SECOND)).unwrap();
    fs::set_permissions(dir.path().join(name), fs::Permissions::from_mode(0o777)).unwrap();
    assert!(matches!(
      load_configuration(path),
      Err(ConfigurationError::Io { .. })
    ));
  }
}

#[cfg(windows)]
#[test]
fn rejects_inherited_application_permissions_without_repair() {
  let home = tempdir().unwrap();
  let store = chillmelon_core::ConfigurationStore::from_home(home.path());
  store.setup().unwrap();
  let app = home.path().join(".chillmelon");
  assert!(
    std::process::Command::new("icacls")
      .arg(&app)
      .arg("/inheritance:e")
      .status()
      .unwrap()
      .success()
  );
  assert!(store.load().is_err());
  assert!(load_configuration(app.join("config.yaml")).is_err());
}

#[cfg(windows)]
#[test]
fn direct_load_rechecks_windows_permissions_between_calls() {
  for (name, rights) in [
    (".", "(DC)"),
    (".", "(WDAC)"),
    (".", "(DE)"),
    (".", "(WO)"),
    (".chillmelon", "W"),
    (".chillmelon/config.yaml", "W"),
  ] {
    let home = tempdir().unwrap();
    let store = chillmelon_core::ConfigurationStore::from_home(home.path());
    store.setup().unwrap();
    let path = home.path().join(".chillmelon/config.yaml");
    load_configuration(&path).unwrap();
    assert!(
      std::process::Command::new("icacls")
        .arg(home.path().join(name))
        .arg("/grant")
        .arg(format!("*S-1-1-0:{rights}"))
        .status()
        .unwrap()
        .success()
    );
    assert!(load_configuration(&path).is_err());
    assert!(store.snapshot().is_err());
  }
}

const FIRST: &str = "550e8400-e29b-41d4-a716-446655440000";
const SECOND: &str = "550e8400-e29b-41d4-a716-446655440001";
#[cfg(not(windows))]
const FIRST_PATH: &str = "/game/one";
#[cfg(windows)]
const FIRST_PATH: &str = "C:/game/one";
#[cfg(not(windows))]
const SECOND_PATH: &str = "/game/two";
#[cfg(windows)]
const SECOND_PATH: &str = "C:/game/two";

fn configuration(first: &str, second: &str, second_id: &str) -> String {
  format!(
    "version: 1\ninstallations:\n  - id: {FIRST}\n    name: '{first}'\n    path: {FIRST_PATH}\n  - id: {second_id}\n    name: '{second}'\n    path: {SECOND_PATH}\nselected_installation: {FIRST}\n"
  )
}

fn write_fixture(path: &std::path::Path, source: &str) {
  use std::io::Write;
  let mut options = fs::OpenOptions::new();
  #[cfg(unix)]
  {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600);
  }
  options
    .create(true)
    .truncate(true)
    .write(true)
    .open(path)
    .unwrap()
    .write_all(source.as_bytes())
    .unwrap();
}

#[test]
fn loads_installations_and_trims_display_names_without_changing_the_file() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  let source = configuration(" Main ", "Secondary", SECOND);
  write_fixture(&path, &source);
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
      fs::metadata(&path).unwrap().permissions().mode() & 0o777,
      0o600
    );
  }
  let config = load_configuration(&path).unwrap();
  assert_eq!(config.installations().len(), 2);
  assert_eq!(config.installations()[0].name(), "Main");
  assert_eq!(config.installations()[0].id().to_string(), FIRST);
  assert_eq!(config.installations()[0].path().to_str(), Some(FIRST_PATH));
  assert_eq!(config.selected_installation().unwrap().to_string(), FIRST);
  assert_eq!(fs::read_to_string(path).unwrap(), source);
}

#[test]
fn missing_configuration_requires_setup_without_creating_any_files() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("missing").join("config.yaml");
  let error = load_configuration(&path).unwrap_err();
  assert!(matches!(error, ConfigurationError::Missing { .. }));
  assert!(error.to_string().contains("setup"));
  assert!(!path.parent().unwrap().exists());
}

#[test]
fn rejects_duplicate_ids_and_case_folded_names() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  for (source, expected) in [
    (
      configuration("one", "two", FIRST),
      "duplicate installation ID",
    ),
    (
      configuration(" AbCx ", "abcx", SECOND),
      "duplicate installation name",
    ),
    (
      configuration("Straße", "STRASSE", SECOND),
      "duplicate installation name",
    ),
    (
      configuration(" \t ", "two", SECOND),
      "empty installation name",
    ),
  ] {
    write_fixture(&path, &source);
    let error = load_configuration(&path).unwrap_err();
    assert!(error.to_string().contains(expected), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
  }
}

#[test]
fn rejects_unknown_fields_invalid_ids_and_dangling_selection() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  let valid = configuration("one", "two", SECOND);
  for (source, expected) in [
    (format!("{valid}future_setting: true\n"), "future_setting"),
    (
      valid.replace(
        &format!("    path: {FIRST_PATH}"),
        &format!("    path: {FIRST_PATH}\n    future_field: x"),
      ),
      "future_field",
    ),
    (valid.replace(FIRST, "not-a-uuid"), "UUID"),
    (
      valid.replace(
        &format!("selected_installation: {FIRST}"),
        "selected_installation: 550e8400-e29b-41d4-a716-446655440099",
      ),
      "selected",
    ),
    (
      valid.replace(&format!("    path: {FIRST_PATH}"), "    path: ''"),
      "empty",
    ),
  ] {
    write_fixture(&path, &source);
    let error = load_configuration(&path).unwrap_err();
    assert!(error.to_string().contains(expected), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
  }
}

#[test]
fn rejects_relative_saved_paths_without_changing_configuration() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  for relative in ["game", "../game"] {
    let source = configuration("one", "two", SECOND).replace(FIRST_PATH, relative);
    write_fixture(&path, &source);
    let error = load_configuration(&path).unwrap_err();
    assert!(error.to_string().contains("absolute"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
  }
}

#[test]
fn reports_unsupported_version_even_when_future_fields_are_present() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  let source = "version: 2\nfuture_setting: true\n";
  write_fixture(&path, source);
  let error = load_configuration(&path).unwrap_err();
  assert!(matches!(
    error,
    ConfigurationError::UnsupportedVersion { version: 2, .. }
  ));
  assert_eq!(fs::read_to_string(path).unwrap(), source);
}

#[test]
fn accepts_an_empty_unselected_configuration_and_rejects_malformed_yaml() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  write_fixture(&path, "version: 1\ninstallations: []\n");
  let config = load_configuration(&path).unwrap();
  assert!(config.installations().is_empty());
  assert!(config.selected_installation().is_none());
  write_fixture(&path, "version: [\n");
  assert!(load_configuration(&path).is_err());
  assert_eq!(fs::read_to_string(path).unwrap(), "version: [\n");
}

#[test]
fn rejects_ambiguous_documents_without_changing_them() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  for source in [
    "version: 1\nversion: 2\ninstallations: []\n",
    "version: 1\ninstallations: []\n---\nversion: 2\ninstallations: []\n",
  ] {
    write_fixture(&path, source);
    assert!(load_configuration(&path).is_err(), "accepted {source}");
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
  }
}
