use std::process::Command;

fn lookup(dir: &std::path::Path, action: &str, text: &str, exit: i32) -> serde_json::Value {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["catalogue", action, "--json", "--"])
    .arg(dir)
    .arg(text)
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(exit));
  assert!(output.stderr.is_empty());
  let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(body["schema_version"], 1);
  assert_eq!(body["ok"], exit == 0);
  body
}

#[test]
fn decimal_details_only_match_ids_even_outside_i64() {
  let temp = tempfile::tempdir().unwrap();
  let dir = temp.path();
  let mut mods: serde_json::Value = serde_json::from_str(include_str!(
    "../../chillmelon-core/tests/fixtures/catalogue-valid.json"
  ))
  .unwrap();
  mods[0]["_id"] = i64::MAX.into();
  mods[0]["name"] = "9223372036854775808".into();
  mods[0]["aliases"] = serde_json::json!(["+9223372036854775808"]);
  mods[0]["versions"][0]["name"] = "-9223372036854775809".into();
  let mut other = mods[0].clone();
  other["_id"] = i64::MIN.into();
  other["name"] = "Other".into();
  mods.as_array_mut().unwrap().push(other);
  chillmelon_core::refresh_catalogue_with_fetcher_at(
    dir.join("catalogue.json"),
    std::time::UNIX_EPOCH,
    |_| Ok(mods.to_string()),
  );

  for text in [
    "9223372036854775808",
    "+9223372036854775808",
    "-9223372036854775809",
  ] {
    assert_eq!(
      lookup(dir, "search", text, 0)["data"]["mods"][0]["id"],
      i64::MAX
    );
    assert_eq!(
      lookup(dir, "details", text, 2)["error"]["code"],
      "catalogue_not_found"
    );
  }
  for (text, id) in [
    ("+9223372036854775807", i64::MAX),
    ("-9223372036854775808", i64::MIN),
  ] {
    assert_eq!(lookup(dir, "details", text, 0)["data"]["mods"][0]["id"], id);
  }
}

#[test]
fn offline_lookup_preserves_entries_and_files() {
  let temp = tempfile::tempdir().unwrap();
  let dir = temp.path();
  let mut mods: serde_json::Value = serde_json::from_str(include_str!(
    "../../chillmelon-core/tests/fixtures/catalogue-valid.json"
  ))
  .unwrap();
  mods[0]["versions"][0]["description"] = "note\n\u{1b}[31m".into();
  let mut second = mods[0].clone();
  second["_id"] = 43.into();
  second["name"] = "Other".into();
  second["aliases"] = serde_json::json!(["Shared", "Unique"]);
  mods[0]["aliases"] = serde_json::json!(["Shared"]);
  mods.as_array_mut().unwrap().push(second);
  chillmelon_core::refresh_catalogue_with_fetcher_at(
    dir.join("catalogue.json"),
    std::time::UNIX_EPOCH,
    |_| Ok(mods.to_string()),
  );
  let files = || {
    std::fs::read_dir(dir)
      .unwrap()
      .map(|entry| {
        let path = entry.unwrap().path();
        (path.clone(), std::fs::read(path).unwrap())
      })
      .collect::<std::collections::BTreeMap<_, _>>()
  };
  let before = files();
  let result = lookup(dir, "search", "HAR", 0);
  let data = &result["data"];
  assert_eq!(data["state"], "stale");
  assert_eq!(data["flags"], "unknown");
  assert_eq!(data["last_successful_refresh_unix_seconds"], 0);
  assert_eq!(data["mods"][0]["id"], 42);
  assert_eq!(data["mods"][1]["id"], 43);
  assert_eq!(
    lookup(dir, "search", "none", 0)["data"]["mods"],
    serde_json::json!([])
  );
  for selector in ["43", "other", "UNIQUE"] {
    let body = lookup(dir, "details", selector, 0);
    let entries = body["data"]["mods"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], 43);
    assert_eq!(entries[0]["versions"][0]["approval_status"], "good");
  }
  assert_eq!(
    lookup(dir, "details", "har", 2)["error"]["code"],
    "catalogue_not_found"
  );
  assert_eq!(
    lookup(dir, "details", "shared", 2)["error"]["code"],
    "catalogue_ambiguous"
  );
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["catalogue", "details"])
    .arg(dir)
    .arg("42")
    .output()
    .unwrap();
  assert!(output.status.success());
  let text = String::from_utf8(output.stdout).unwrap();
  assert!(text.contains("Shared"));
  let empty = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["catalogue", "search"])
    .arg(dir)
    .arg("none")
    .output()
    .unwrap();
  assert!(empty.status.success());
  assert!(
    String::from_utf8(empty.stdout)
      .unwrap()
      .contains("No matches")
  );
  assert!(text.contains("stale") && text.contains("note\\n") && !text.contains('\x1b'));
  assert_eq!(before, files());
}

#[test]
fn lookup_rejects_bad_input_and_never_repairs_caches() {
  let temp = tempfile::tempdir().unwrap();
  let file = temp.path().join("catalogue.json");
  for action in ["search", "details"] {
    assert_eq!(
      lookup(temp.path(), action, " ", 2)["error"]["code"],
      "invalid_arguments"
    );
    assert_eq!(
      lookup(&temp.path().join("missing"), action, "x", 1)["error"]["code"],
      "catalogue_unavailable"
    );
    assert!(!temp.path().join("missing").exists());
    std::fs::write(&file, "bad").unwrap();
    assert_eq!(
      lookup(temp.path(), action, "x", 1)["error"]["code"],
      "catalogue_unavailable"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "bad");
  }
}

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
fn refresh_rejects_a_missing_override_value() {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["catalogue", "refresh", "--cache-directory", "--json"])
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
