use std::process::Command;

#[test]
fn list_never_creates_a_missing_cache() {
  let temp = tempfile::tempdir().unwrap();
  let dir = temp.path().join("absent");
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["catalogue", "list"])
    .arg(&dir)
    .arg("--json")
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(1));
  assert!(output.stderr.is_empty());
  let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(body["schema_version"], 1);
  assert_eq!(body["error"]["code"], "catalogue_unavailable");
  assert!(!dir.exists());
}

#[test]
fn list_reads_a_validated_snapshot_offline() {
  let temp = tempfile::tempdir().unwrap();
  chillmelon_core::refresh_catalogue_with_fetcher_at(
    temp.path().join("catalogue.json"),
    std::time::UNIX_EPOCH,
    |_| Ok(include_str!("../../chillmelon-core/tests/fixtures/catalogue-valid.json").into()),
  );
  for json in [false, true] {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chillmelon"));
    cmd.args(["catalogue", "list"]).arg(temp.path());
    if json {
      cmd.arg("--json");
    }
    let output = cmd.output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Synthetic Example Mod"));
    assert!(text.contains("stale"));
    assert!(text.contains("unknown"));
    if json {
      let body: serde_json::Value = serde_json::from_str(&text).unwrap();
      assert_eq!(body["data"]["mods"][0]["id"], 42);
      assert_eq!(body["data"]["last_successful_refresh_unix_seconds"], 0);
    }
  }
}

#[test]
fn refresh_requires_a_directory_argument() {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["catalogue", "refresh", "--json"])
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(2));
  let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(body["error"]["code"], "invalid_arguments");
}

#[test]
fn corrupt_cache_is_preserved_and_reported() {
  let temp = tempfile::tempdir().unwrap();
  let file = temp.path().join("catalogue.json");
  std::fs::write(&file, "invalid").unwrap();
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["catalogue", "list"])
    .arg(temp.path())
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(1));
  assert!(output.stdout.is_empty());
  assert!(
    String::from_utf8(output.stderr)
      .unwrap()
      .contains("Catalogue unavailable")
  );
  assert_eq!(std::fs::read_to_string(file).unwrap(), "invalid");
}
