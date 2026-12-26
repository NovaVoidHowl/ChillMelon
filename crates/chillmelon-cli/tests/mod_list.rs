use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::tempdir;

fn run(args: &[&str], status: i32) -> Output {
  let output = Command::new(env!("CARGO_BIN_EXE_chillmelon"))
    .args(["mod", "list"])
    .args(args)
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(status), "{output:?}");
  output
}

fn result(args: &[&str], status: i32) -> Value {
  let output = run(args, status);
  assert!(output.stderr.is_empty());
  let value: Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(value["schema_version"], 1);
  assert_eq!(value["ok"], status == 0);
  value
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, (fs::FileType, Vec<u8>)> {
  let mut entries = BTreeMap::new();
  let mut dirs = vec![root.to_path_buf()];
  while let Some(dir) = dirs.pop() {
    for entry in fs::read_dir(dir).unwrap() {
      let entry = entry.unwrap();
      let path = entry.path();
      let kind = entry.file_type().unwrap();
      let bytes = if kind.is_file() {
        fs::read(&path).unwrap()
      } else {
        Vec::new()
      };
      entries.insert(path.strip_prefix(root).unwrap().to_owned(), (kind, bytes));
      if kind.is_dir() {
        dirs.push(path);
      }
    }
  }
  entries
}

#[test]
fn lists_files_and_scan_issues_without_writes() {
  let dir = tempdir().unwrap();
  let root = dir.path();
  fs::write(root.join("ChilloutVR.exe"), b"fixture").unwrap();
  fs::create_dir(root.join("ChilloutVR_Data")).unwrap();
  fs::create_dir(root.join("Mods")).unwrap();
  fs::write(root.join("Plugins"), b"file").unwrap();
  for name in ["z.DLL", "a.dll", "skip.txt"] {
    fs::write(root.join("Mods").join(name), b"invalid").unwrap();
  }
  fs::write(root.join("Mods/z\u{2028}.DLL"), b"invalid").unwrap();
  let path = root.to_str().unwrap();
  let before = snapshot(root);
  let human = String::from_utf8(run(&[path], 0).stdout).unwrap();
  assert_eq!(snapshot(root), before);
  for text in [
    "a.dll",
    "z.DLL",
    "malformed",
    "not_directory",
    "missing",
    "unavailable",
  ] {
    assert!(human.contains(text), "{human}");
  }
  assert!(!human.contains('\u{2028}'));
  assert!(human.contains(r"z\u{2028}.DLL"));
  let data = &result(&[path, "--json"], 0)["data"];
  assert_eq!(snapshot(root), before);
  assert_eq!(data["identification"], "unavailable");
  assert_eq!(data["files"].as_array().unwrap().len(), 3);
  let first = &data["files"][0];
  assert_eq!(
    first["path"],
    root.join("Mods").join("a.dll").to_str().unwrap()
  );
  assert_eq!(first["inspection"], "malformed");
  assert!(!first["error"].as_str().unwrap().is_empty());
  assert_eq!(data["issues"].as_array().unwrap().len(), 5);
  assert_eq!(data["issues"][0]["kind"], "missing");
  assert_eq!(data["issues"][2]["kind"], "not_directory");
}

#[test]
fn requires_one_valid_game_path() {
  let dir = tempdir().unwrap();
  let path = dir.path().to_str().unwrap();
  for args in [&["--json"][..], &["", "--json"], &[path, path, "--json"]] {
    assert_eq!(result(args, 2)["error"]["code"], "invalid_arguments");
  }
  assert_eq!(
    result(&[path, "--json"], 2)["error"]["code"],
    "invalid_directory"
  );
  assert!(!run(&[path], 2).stderr.is_empty());
  assert!(
    result(&["--help", "--json"], 0)["data"]["help"]
      .as_str()
      .unwrap()
      .contains("mod list <game-path>")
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
  bytes
}

#[test]
fn reports_metadata_and_duplicates_without_catalogue_claims() {
  let dir = tempdir().unwrap();
  let root = dir.path();
  fs::write(root.join("ChilloutVR.exe"), b"fixture").unwrap();
  fs::create_dir(root.join("ChilloutVR_Data")).unwrap();
  fs::create_dir_all(root.join("Plugins/Retired")).unwrap();
  let dll = decode_compiler_fixture();
  for name in ["one.dll", "two.dll"] {
    fs::write(root.join("Plugins/Retired").join(name), &dll).unwrap();
  }
  let path = root.to_str().unwrap();
  let data = &result(&["--json", path], 0)["data"];
  assert_eq!(data["files"][0]["metadata"][0]["name"], "Compiled Fixture");
  assert_eq!(data["conflicts"][0]["paths"].as_array().unwrap().len(), 2);
  let human = String::from_utf8(run(&[path], 0).stdout).unwrap();
  assert!(human.contains("Compiled Fixture"));
  assert!(human.contains("Conflict"));
  assert!(!human.contains("unmatched"));
}
