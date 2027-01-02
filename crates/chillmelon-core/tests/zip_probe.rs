//! Fixture-only, bounded, stored ZIP profile. No extraction or game access.
use sha2::{Digest, Sha512};
use std::{
  collections::BTreeMap,
  fs::{self, File},
  io::{Cursor, Read, Write},
  path::Path,
};
use tempfile::{NamedTempFile, tempdir};
use zip::{CompressionMethod::Stored, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MIB: u64 = 1 << 20;

#[test]
fn reserve_is_per_volume_and_rechecked_before_each_phase() {
  let mut plan = vec![
    // Volume, phase, additional bytes. The backup remains live during replacement.
    ("backup", 0, 199 * MIB),
    ("backup", 0, MIB), // ZIP and filesystem overhead
    ("backup", 1, 200 * MIB),
    ("game", 0, 100 * MIB),
    ("game", 1, 400 * MIB), // staging
    ("game", 1, 300 * MIB), // replacements
    ("game", 1, 290 * MIB), // rollback
    ("game", 1, 6 * MIB),   // database
    ("game", 1, 4 * MIB),   // journal
  ];
  let fit = BTreeMap::from([("backup", 264 * MIB), ("game", 1100 * MIB)]);
  assert_eq!(required(&plan).unwrap(), fit);
  // Each phase gets a fresh observation, even after a successful preflight.
  for stop in 0..3 {
    let mut completed = vec![];
    for phase in 0..3 {
      let mut snapshot = fit.clone();
      if phase == stop {
        snapshot.insert("backup", 264 * MIB - 1);
      }
      if !enough(&plan, &snapshot) {
        break;
      }
      completed.push(phase);
    }
    assert_eq!(completed, (0..stop).collect::<Vec<_>>());
  }
  let mut free = fit.clone();
  assert!(enough(&plan, &free));
  free.insert("game", 1100 * MIB - 1);
  free.insert("backup", 9999 * MIB);
  assert!(!enough(&plan, &free));
  free.remove("game");
  assert!(!enough(&plan, &free));
  plan.push(("game", 1, 1));
  assert_eq!(required(&plan).unwrap()["game"], 1100 * MIB + 2);
  assert!(required(&[("a", 0, u64::MAX)]).is_none());
  plan.push(("game", 1, u64::MAX));
  assert!(!enough(&plan, &fit));
}

fn inventory() -> Vec<Entry> {
  vec![
    ("bin/runner", FileData(b"abc", true, false)),
    ("mods/empty", FileData(b"", false, true)),
    ("mods/new", Absent),
  ]
}

#[test]
fn published_bytes_flags_and_absence_match_independent_expectations() {
  let dir = tempdir().unwrap();
  let path = dir.path().join("set.probe");
  let expected = inventory();
  let live = inventory();
  let mut archive = ZipArchive::new(Cursor::new(encode(&live).unwrap())).unwrap();
  let mut text = String::new();
  archive
    .by_name("inventory")
    .unwrap()
    .read_to_string(&mut text)
    .unwrap();
  assert_eq!(
    text,
    format!(
      "zip-probe-v1\nbin/runner 3 true false {}\nmods/empty 0 false true {}\nmods/new absent\n",
      hash(b"abc"),
      hash(b"")
    )
  );
  assert_eq!(archive.len(), 3);
  let state = publish(&path, &expected, &live, || live.clone()).unwrap();
  assert_eq!(state, Verified);
  assert!(verify(&path, &expected).is_ok());
  assert_eq!(
    hash(b"abc"),
    concat!(
      "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a",
      "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    )
  );
  for change in [
    ("bin/runner", FileData(b"xyz", true, false)),
    ("bin/runner", FileData(b"abc", false, false)),
    ("mods/empty", FileData(b"", false, false)),
    ("mods/new", FileData(b"", false, false)),
    ("mods/other", Absent),
  ] {
    let mut wrong = inventory();
    let index = match change.0 {
      "bin/runner" => 0,
      "mods/empty" => 1,
      _ => 2,
    };
    wrong[index] = change;
    assert!(verify(&path, &wrong).is_err());
  }
  assert!(verify(&path, &expected[..1]).is_err());
  assert!(verify(&path, &expected[1..]).is_err());
}

#[test]
fn reject_unsafe_sources_and_unsupported_sizes() {
  for name in [
    "", "/abs", "../x", "a/../x", "a//x", "a/.", "C:/x", "a\\b", "aux.txt", "x.", "a:b", "a\0b",
  ] {
    assert!(encode(&[(name, Absent)]).is_err(), "{name:?}");
  }
  for extra in [
    ("bin/runner", Absent),
    ("BIN/runner", Absent),
    ("bin", Absent),
    ("link", Link),
  ] {
    let mut items = inventory();
    items.push(extra);
    assert!(encode(&items).is_err());
  }
  assert!(encode(&[("huge", FileData(&[0; LIMIT + 1], false, false))]).is_err());
  let full = ("full", FileData(&[0; LIMIT], false, false));
  assert!(encode(&[full.clone(), ("one", FileData(b"x", false, false))]).is_err());
  let length = encode(&[full]).unwrap().len() as u64;
  assert!(length > LIMIT as u64);
  assert!(!enough(
    &[("backup", 0, length)],
    &Space::from([("backup", 64 * MIB + LIMIT as u64)])
  ));
}

#[test]
fn malformed_members_never_verify() {
  let dir = tempdir().unwrap();
  let path = dir.path().join("bad.probe");
  let expected = inventory();
  let good = encode(&expected).unwrap();
  let reject = |bytes: &[u8]| {
    fs::write(&path, bytes).unwrap();
    assert!(verify(&path, &expected).is_err());
  };
  let mut forged = inventory();
  forged[0].1 = FileData(b"xyz", true, false);
  reject(&encode(&forged).unwrap()); // Consistent internal hashes, wrong approved contents.
  reject(&good[..good.len() - 1]);
  reject(&vec![0; MAX_ZIP + 1]);
  let mut corrupt = good.clone();
  let pos = positions(&good, b"abc").last().unwrap();
  corrupt[pos] ^= 1;
  reject(&corrupt);
  // Alter local only, or both local and central names.
  for name in [b"../x/tools", b"bin/runner"] {
    let mut changed = good.clone();
    let headers: Vec<_> = positions(&good, b"mods/empty")
      .filter(|i| *i > pos)
      .collect();
    assert_eq!(headers.len(), 2);
    for pos in headers {
      changed[pos..pos + 10].copy_from_slice(name);
      reject(&changed);
    }
  }
  let mut bomb = good.clone();
  let central = offset(&good, b"PK\x01\x02");
  bomb[central + 24..central + 28].copy_from_slice(&u32::MAX.to_le_bytes());
  reject(&bomb);
  let mut link = good.clone();
  link[central + 38..central + 42].copy_from_slice(&(0o120777_u32 << 16).to_le_bytes());
  reject(&link);
}

fn positions<'a>(bytes: &'a [u8], needle: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
  bytes
    .windows(needle.len())
    .enumerate()
    .filter_map(move |(i, w)| (w == needle).then_some(i))
}

fn offset(bytes: &[u8], needle: &[u8]) -> usize {
  positions(bytes, needle).next().unwrap()
}

#[test]
fn failed_publication_and_drift_keep_evidence_but_block_use() {
  let dir = tempdir().unwrap();
  let path = dir.path().join("set.probe");
  let expected = inventory();
  let mut changed = inventory();
  changed[0].1 = FileData(b"new", true, false);
  assert!(publish(&path, &expected, &changed, inventory).is_err());
  assert!(!path.exists());
  fs::write(&path, b"prior").unwrap();
  assert!(publish(&path, &expected, &expected, inventory).is_err());
  assert_eq!(fs::read(&path).unwrap(), b"prior");
  let other = dir.path().join("other.probe");
  assert!(publish(&other, &expected, &expected, || changed).is_err());
  assert!(other.exists());
  let bad = dir.path().join("bad.probe");
  assert!(
    publish(&bad, &expected, &expected, || {
      fs::write(&bad, b"incomplete").unwrap();
      inventory()
    })
    .is_err()
  );
  assert_eq!(fs::read(&bad).unwrap(), b"incomplete");
}

#[test]
fn unverified_sets_stay_excluded_and_failed_plans_keep_verified_sets() {
  let dir = tempdir().unwrap();
  let path = dir.path().join("set.probe");
  let partial = dir.path().join("partial.probe");
  fs::write(&partial, b"PK").unwrap();
  let mut sets = BTreeMap::new();
  let verified = publish(&path, &inventory(), &inventory(), inventory).unwrap();
  for (candidate, state, plan_failed) in [(&partial, None, false), (&path, Some(verified), true)] {
    if let Some(Verified) = state {
      sets.insert(candidate, if plan_failed { "pinned" } else { "available" });
    }
  }
  assert!(!sets.contains_key(&partial));
  assert!(verify(&partial, &inventory()).is_err());
  assert_eq!(fs::read(&partial).unwrap(), b"PK");
  assert_eq!(sets[&path], "pinned");
  verify(&path, &inventory()).unwrap();
}

type Cost = (&'static str, u8, u64);
type Space = BTreeMap<&'static str, u64>;

// Costs are already rounded allocations, without compression or deletion credits.
fn required(plan: &[Cost]) -> Option<Space> {
  let mut totals = BTreeMap::new();
  let mut peaks = Space::new();
  for &(volume, phase, bytes) in plan {
    let sum = totals.entry((volume, phase)).or_insert(0_u64);
    *sum = sum.checked_add(bytes)?;
    let peak = peaks.entry(volume).or_default();
    *peak = (*peak).max(*sum);
  }
  for peak in peaks.values_mut() {
    *peak = peak.checked_add((64 * MIB).max(peak.div_ceil(10)))?;
  }
  Some(peaks)
}

fn enough(plan: &[Cost], free: &Space) -> bool {
  required(plan).is_some_and(|needed| needed.iter().all(|(v, n)| free.get(v) >= Some(n)))
}

const LIMIT: usize = 64 * 1024;
const MAX_ZIP: usize = 2 * LIMIT;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Entry = (&'static str, Source);

#[derive(Clone, PartialEq)]
enum Source {
  FileData(&'static [u8], bool, bool), // contents, executable, read-only
  Absent,
  Link,
}
use Source::*;

fn hash(bytes: &[u8]) -> String {
  use std::fmt::Write;
  let mut hex = String::with_capacity(128);
  for byte in Sha512::digest(bytes) {
    write!(hex, "{byte:02x}").unwrap();
  }
  hex
}

fn safe(path: &str) -> bool {
  path.len() <= 200
    && path.split('/').all(|part| {
      let stem = part.split('.').next().unwrap().to_ascii_uppercase();
      !part.is_empty()
        && !part.ends_with('.')
        && part
          .bytes()
          .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
          && stem.ends_with(|c: char| c.is_ascii_digit())
          && (stem.starts_with("COM") || stem.starts_with("LPT")))
    })
}

fn manifest(items: &[Entry]) -> Result<Vec<u8>> {
  if items.is_empty() || items.len() > 32 {
    return Err("inventory count".into());
  }
  let mut names = Vec::<String>::new();
  let mut text = String::from("zip-probe-v1\n");
  let mut total = 0;
  for &(path, ref source) in items {
    if !safe(path) {
      return Err("unsupported path".into());
    }
    let key = path.to_ascii_lowercase();
    if names
      .iter()
      .any(|n| n == &key || n.starts_with(&format!("{key}/")) || key.starts_with(&format!("{n}/")))
    {
      return Err("overlapping paths".into());
    }
    names.push(key);
    match source {
      Absent => text.push_str(&format!("{path} absent\n")),
      Link => return Err("link".into()),
      FileData(bytes, exec, readonly) => {
        if bytes.len() > LIMIT - total {
          return Err("payload budget".into());
        }
        total += bytes.len();
        text.push_str(&format!(
          "{path} {} {exec} {readonly} {}\n",
          bytes.len(),
          hash(bytes)
        ));
      }
    }
  }
  Ok(text.into_bytes())
}

fn encode(items: &[Entry]) -> Result<Vec<u8>> {
  let metadata = manifest(items)?;
  let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
  let options = SimpleFileOptions::default()
    .compression_method(Stored)
    .last_modified_time(zip::DateTime::default());
  writer.start_file("inventory", options)?;
  writer.write_all(&metadata)?;
  for (path, source) in items {
    if let FileData(bytes, ..) = source {
      writer.start_file(format!("files/{path}"), options)?;
      writer.write_all(bytes)?;
    }
  }
  let bytes = writer.finish()?.into_inner();
  if bytes.len() > MAX_ZIP {
    return Err("ZIP budget".into());
  }
  Ok(bytes)
}

fn verify(path: &Path, expected: &[Entry]) -> Result<()> {
  let mut bytes = Vec::new();
  File::open(path)?
    .take(MAX_ZIP as u64 + 1)
    .read_to_end(&mut bytes)?;
  // Exact fixture encoding also binds local headers, duplicate names and trailing data.
  // Reject deviations before giving any untrusted size or count to the ZIP reader.
  if bytes != encode(expected)? {
    return Err("non-canonical or changed ZIP".into());
  }
  let mut zip = ZipArchive::new(Cursor::new(bytes))?;
  let metadata = manifest(expected)?;
  let members = std::iter::once(("inventory".to_owned(), metadata.as_slice())).chain(
    expected.iter().filter_map(|(path, source)| match source {
      FileData(data, ..) => Some((format!("files/{path}"), *data)),
      _ => None,
    }),
  );
  let mut count = 0;
  for (name, data) in members {
    let file = zip.by_index(count)?;
    let size = data.len() as u64;
    if file.name_raw() != name.as_bytes()
      || !file.is_file()
      || file.is_symlink()
      || file.compression() != Stored
      || file.size() != size
      || file.compressed_size() != size
    {
      return Err("unexpected member".into());
    }
    let mut actual = Vec::new();
    file.take(size + 1).read_to_end(&mut actual)?;
    if actual.len() != data.len() || hash(&actual) != hash(data) || actual != data {
      return Err("payload mismatch".into());
    }
    count += 1;
  }
  if count != zip.len() {
    return Err("member count".into());
  }
  Ok(())
}

#[derive(Debug, PartialEq)]
struct Verified;

fn publish(
  path: &Path,
  expected: &[Entry],
  live: &[Entry],
  recheck: impl FnOnce() -> Vec<Entry>,
) -> Result<Verified> {
  if live != expected {
    return Err("changed before backup".into());
  }
  let mut tmp = NamedTempFile::new_in(path.parent().unwrap())?;
  tmp.write_all(&encode(live)?)?;
  tmp.flush()?;
  tmp.as_file().sync_all()?;
  let pending = tmp.into_temp_path();
  pending.persist_noclobber(path).map_err(|e| e.error)?;
  let after = recheck();
  verify(path, expected)?;
  if after != expected {
    return Err("changed during backup".into());
  }
  Ok(Verified)
}
