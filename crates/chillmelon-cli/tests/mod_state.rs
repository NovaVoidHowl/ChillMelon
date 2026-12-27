mod common;

use common::snapshot;
use serde_json::{Value, json};
use std::{fs, process::Command, time::UNIX_EPOCH};

fn run(args: &[&str], code: i32) -> Value {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["mod", "state", "--json"])
    .args(args)
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(code), "{output:?}");
  assert!(output.stderr.is_empty());
  let body: Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(body["schema_version"], 1);
  assert_eq!(body["ok"], code == 0);
  body
}

#[test]
fn requires_both_paths() {
  for args in [
    &[][..],
    &["game"],
    &["", "cache"],
    &["game", ""],
    &["game", "-cache"],
    &["a", "b", "c"],
  ] {
    assert_eq!(run(args, 2)["error"]["code"], "invalid_arguments");
  }
  assert_eq!(
    run(&["--", "-game", "-cache"], 2)["error"]["code"],
    "invalid_directory"
  );
  assert!(
    run(&["--help"], 0)["data"]["help"]
      .as_str()
      .unwrap()
      .contains("mod state")
  );
}

fn decode_compiler_fixture() -> Vec<u8> {
  let encoded = include_str!("../../chillmelon-core/tests/fixtures/compiler_fixture.hex");
  let mut lines = encoded.lines();
  let mut bytes = vec![0; lines.next().unwrap().parse().unwrap()];
  for line in lines {
    let (offset, hex) = line.split_once(':').unwrap();
    let offset = usize::from_str_radix(offset, 16).unwrap();
    for (index, pair) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
      let text = std::str::from_utf8(pair).unwrap();
      bytes[offset + index] = u8::from_str_radix(text, 16).unwrap();
    }
  }
  // With fresh data these numeric versions would indicate an update.
  let original = b"2026.1-beta+local";
  let start = bytes
    .windows(original.len())
    .position(|s| s == original)
    .unwrap();
  bytes[start..start + original.len()].copy_from_slice(b"1.2.1234567890123");
  bytes
}

#[test]
fn offline_scan_preserves_files_and_uncertainty() {
  let dir = tempfile::tempdir().unwrap();
  let root = dir.path();
  let cache = root.join("cache");
  fs::write(root.join("ChilloutVR.exe"), []).unwrap();
  fs::create_dir(root.join("ChilloutVR_Data")).unwrap();
  fs::create_dir_all(root.join("Mods/Broken")).unwrap();
  for path in ["Mods/a.dll", "Mods/Broken/b.dll"] {
    fs::write(root.join(path), decode_compiler_fixture()).unwrap();
  }
  fs::write(root.join("Mods/z.dll"), b"bad").unwrap();
  let args = [root.to_str().unwrap(), cache.to_str().unwrap()];
  for count in 0..=2 {
    let mut entry: Value = serde_json::from_str::<Value>(include_str!(
      "../../chillmelon-core/tests/fixtures/catalogue-valid.json"
    ))
    .unwrap()[0]
      .clone();
    entry["aliases"] = json!(["Compiled Fixture"]);
    entry["name"] = json!("unsafe\nname");
    entry["versions"][0]["modVersion"] = json!("9999.0.0");
    let mods: Vec<_> = (0..count)
      .map(|id| {
        entry["_id"] = json!(id + 1);
        entry.clone()
      })
      .collect();
    chillmelon_core::refresh_catalogue_with_fetcher_at(
      cache.join("catalogue.json"),
      UNIX_EPOCH,
      |_| Ok(json!(mods).to_string()),
    );
    let before = snapshot(root);
    let data = &run(&args, 0)["data"];
    assert_eq!(data["catalogue"]["state"], "stale");
    assert_eq!(data["catalogue"]["last_successful_refresh_unix_seconds"], 0);
    assert_eq!(data["conflicts"].as_array().unwrap().len(), 1);
    assert!(!data["issues"].as_array().unwrap().is_empty());
    let files = data["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    assert!(files.iter().any(|f| f["inspection"] == "malformed"));
    assert!(files.iter().any(
      |f| f["location"] == "mods_broken" && f["metadata"][0]["version"] == "1.2.1234567890123"
    ));
    for file in files.iter().filter(|f| f["inspection"] == "recognised") {
      assert_eq!(
        file["identification"],
        ["unknown", "unique", "ambiguous"][count]
      );
      assert_eq!(file["relationship"], "unknown");
      if count == 1 {
        assert_eq!(file["catalogue_id"], 1);
        assert_eq!(file["status"], "good");
      }
      if count == 2 {
        assert_eq!(file["candidate_ids"], json!([1, 2]));
        assert_eq!(data["catalogue_only"][0]["ambiguous_candidate"], true);
      }
    }
    let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
      .args(["mod", "state"])
      .args(args)
      .output()
      .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    if count > 0 {
      assert!(text.contains(r"unsafe\nname"));
    }
    assert!(text.contains("stale") && !text.contains("unsafe\nname"));
    assert_eq!(snapshot(root), before);
  }
  fs::write(cache.join("catalogue.json"), b"bad").unwrap();
  for path in ["cache", "absent"] {
    let before = snapshot(root);
    let data = &run(&[args[0], root.join(path).to_str().unwrap()], 0)["data"];
    assert_eq!(data["catalogue"]["state"], "unavailable");
    assert!(data["catalogue"]["error"].is_string());
    assert_eq!(data["files"][0]["identification"], "unavailable");
    assert_eq!(snapshot(root), before);
  }
}
