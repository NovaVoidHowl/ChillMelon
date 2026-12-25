use std::fs;

use chillmelon_core::{ConfigurationError, load_configuration};
use tempfile::tempdir;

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

#[test]
fn loads_installations_and_trims_display_names_without_changing_the_file() {
  let temp = tempdir().unwrap();
  let path = temp.path().join("config.yaml");
  let source = configuration(" Main ", "Secondary", SECOND);
  fs::write(&path, &source).unwrap();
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
    fs::write(&path, &source).unwrap();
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
    fs::write(&path, &source).unwrap();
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
    fs::write(&path, &source).unwrap();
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
  fs::write(&path, source).unwrap();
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
  fs::write(&path, "version: 1\ninstallations: []\n").unwrap();
  let config = load_configuration(&path).unwrap();
  assert!(config.installations().is_empty());
  assert!(config.selected_installation().is_none());
  fs::write(&path, "version: [\n").unwrap();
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
    fs::write(&path, source).unwrap();
    assert!(load_configuration(&path).is_err(), "accepted {source}");
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
  }
}
