use chillmelon_core::{
  CatalogueMatch, CatalogueMod, InstalledDllLocation, InstalledModInspection, MissingLocationKind,
  discover_installed_mods, parse_mod_catalogue,
};
use std::collections::BTreeMap;
use std::fs;

fn decode_compiler_fixture() -> Vec<u8> {
  let encoded = include_str!("fixtures/compiler_fixture.hex");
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

fn replace_once(bytes: &mut [u8], from: &[u8], to: &[u8]) {
  assert_eq!(from.len(), to.len());
  let index = bytes
    .windows(from.len())
    .position(|window| window == from)
    .expect("fixture marker exists");
  bytes[index..index + from.len()].copy_from_slice(to);
}

fn file_name(path: &std::path::Path) -> String {
  path.file_name().unwrap().to_string_lossy().to_string()
}

fn fixture_catalogue() -> Vec<CatalogueMod> {
  parse_mod_catalogue(
    r#"[
      {
        "_id": 10,
        "category": "Utilities",
        "aliases": ["Previous Fixture"],
        "versions": [{
          "_version": 1,
          "name": "Compiled Fixture",
          "modVersion": "1.0.0",
          "modType": "Mod",
          "author": "Fixture Author",
          "description": "fixture",
          "downloadLink": "https://example.invalid/a",
          "sourceLink": "https://example.invalid/b"
        }]
      },
      {
        "_id": 11,
        "category": "Utilities",
        "aliases": ["Conflict Fixture"],
        "versions": [{
          "_version": 2,
          "name": "Anything Else",
          "modVersion": "1.0.0",
          "modType": "Mod",
          "author": "Fixture Author",
          "description": "fixture",
          "downloadLink": "https://example.invalid/c",
          "sourceLink": "https://example.invalid/d"
        }]
      },
      {
        "_id": 12,
        "category": "Utilities",
        "aliases": ["Another Alias"],
        "versions": [{
          "_version": 3,
          "name": "Conflict Fixture",
          "modVersion": "1.0.0",
          "modType": "Mod",
          "author": "Fixture Author",
          "description": "fixture",
          "downloadLink": "https://example.invalid/e",
          "sourceLink": "https://example.invalid/f"
        }]
      }
    ]"#,
  )
  .unwrap()
}

#[test]
fn discovers_and_classifies_installed_mod_dlls() {
  let temp = tempfile::tempdir().unwrap();
  let game = temp.path();
  for path in ["Mods", "Mods/Retired", "Plugins", "Plugins/Retired"] {
    fs::create_dir_all(game.join(path)).unwrap();
  }
  fs::create_dir_all(game.join("Mods/Desktop")).unwrap();

  let compiled = decode_compiler_fixture();
  fs::write(game.join("Mods/recognised.dll"), &compiled).unwrap();
  fs::write(game.join("Plugins/duplicate.dll"), &compiled).unwrap();
  fs::write(game.join("Mods/readme.txt"), b"not a dll").unwrap();
  fs::write(game.join("Mods/Desktop/nested.dll"), &compiled).unwrap();

  let mut unknown = compiled.clone();
  replace_once(&mut unknown, b"Compiled Fixture", b"Unlisted Fixture");
  fs::write(game.join("Plugins/Retired/unknown.dll"), &unknown).unwrap();

  let mut ambiguous = compiled.clone();
  replace_once(&mut ambiguous, b"Compiled Fixture", b"Conflict Fixture");
  fs::write(game.join("Plugins/ambiguous.dll"), &ambiguous).unwrap();

  let mut no_metadata = compiled.clone();
  replace_once(
    &mut no_metadata,
    b"MelonInfoAttribute",
    b"OtherInfoAttribute",
  );
  fs::write(game.join("Mods/Retired/no_metadata.dll"), &no_metadata).unwrap();

  fs::write(game.join("Mods/invalid.dll"), b"not-a-dll").unwrap();

  let catalogue = fixture_catalogue();
  let report = discover_installed_mods(game, &catalogue);
  assert_eq!(report.missing_locations.len(), 2);
  assert!(report.missing_locations.iter().any(|issue| {
    issue.location == InstalledDllLocation::ModsBroken && issue.kind == MissingLocationKind::Missing
  }));
  assert!(report.missing_locations.iter().any(|issue| {
    issue.location == InstalledDllLocation::PluginsBroken
      && issue.kind == MissingLocationKind::Missing
  }));
  assert_eq!(report.conflicts.len(), 1);
  let conflict = &report.conflicts[0];
  assert_eq!(conflict.name, "Compiled Fixture");
  let mut conflict_files: Vec<_> = conflict.paths.iter().map(|path| file_name(path)).collect();
  conflict_files.sort();
  assert_eq!(conflict_files, vec!["duplicate.dll", "recognised.dll"]);

  let mut files = BTreeMap::new();
  for file in report.files {
    files.insert(file_name(&file.path), file);
  }
  assert!(!files.contains_key("nested.dll"));
  assert!(!files.contains_key("readme.txt"));

  let recognised = files.get("recognised.dll").unwrap();
  assert_eq!(recognised.location, InstalledDllLocation::Mods);
  let InstalledModInspection::Recognised(recognised) = &recognised.inspection else {
    panic!("expected recognised metadata");
  };
  assert_eq!(recognised.metadata.len(), 1);
  assert_eq!(recognised.metadata[0].name, "Compiled Fixture");
  assert_eq!(recognised.catalogue_id, Some(10));
  assert_eq!(
    recognised.catalogue_match,
    CatalogueMatch::Unique { id: 10 }
  );

  let duplicate = files.get("duplicate.dll").unwrap();
  assert_eq!(duplicate.location, InstalledDllLocation::Plugins);
  let InstalledModInspection::Recognised(duplicate) = &duplicate.inspection else {
    panic!("expected duplicate recognised metadata");
  };
  assert_eq!(duplicate.metadata[0].name, "Compiled Fixture");
  assert_eq!(duplicate.catalogue_id, Some(10));

  let unknown = files.get("unknown.dll").unwrap();
  assert_eq!(unknown.location, InstalledDllLocation::PluginsRetired);
  let InstalledModInspection::Recognised(unknown) = &unknown.inspection else {
    panic!("expected unknown recognised metadata");
  };
  assert_eq!(unknown.metadata[0].name, "Unlisted Fixture");
  assert_eq!(unknown.catalogue_id, None);
  assert_eq!(unknown.catalogue_match, CatalogueMatch::Unmatched);

  let ambiguous = files.get("ambiguous.dll").unwrap();
  assert_eq!(ambiguous.location, InstalledDllLocation::Plugins);
  let InstalledModInspection::Recognised(ambiguous) = &ambiguous.inspection else {
    panic!("expected ambiguous recognised metadata");
  };
  assert_eq!(ambiguous.metadata[0].name, "Conflict Fixture");
  assert_eq!(ambiguous.catalogue_id, None);
  assert_eq!(
    ambiguous.catalogue_match,
    CatalogueMatch::Ambiguous { ids: vec![11, 12] }
  );

  let no_metadata = files.get("no_metadata.dll").unwrap();
  assert_eq!(no_metadata.location, InstalledDllLocation::ModsRetired);
  assert!(matches!(
    no_metadata.inspection,
    InstalledModInspection::Unsupported { .. }
  ));

  let invalid = files.get("invalid.dll").unwrap();
  assert_eq!(invalid.location, InstalledDllLocation::Mods);
  assert!(matches!(
    invalid.inspection,
    InstalledModInspection::Malformed { .. }
  ));
}

#[test]
fn reports_missing_standard_locations() {
  let temp = tempfile::tempdir().unwrap();
  let report = discover_installed_mods(temp.path(), &[]);

  assert!(report.files.is_empty());
  assert!(report.conflicts.is_empty());
  assert_eq!(report.missing_locations.len(), 6);
  let kinds: Vec<_> = report
    .missing_locations
    .iter()
    .map(|issue| issue.kind)
    .collect();
  assert!(
    kinds
      .iter()
      .all(|kind| *kind == MissingLocationKind::Missing)
  );
}

#[test]
fn groups_alias_and_current_name_by_unique_catalogue_id() {
  let temp = tempfile::tempdir().unwrap();
  let mods = temp.path().join("Mods");
  fs::create_dir(&mods).unwrap();
  let mut dll = decode_compiler_fixture();
  fs::write(mods.join("current.dll"), &dll).unwrap();
  replace_once(&mut dll, b"Compiled Fixture", b"Previous Fixture");
  fs::write(mods.join("alias.dll"), &dll).unwrap();

  let report = discover_installed_mods(temp.path(), &fixture_catalogue());
  assert_eq!(report.conflicts.len(), 1);
  assert_eq!(report.conflicts[0].name, "Compiled Fixture");
  assert_eq!(
    report.conflicts[0].paths,
    [mods.join("alias.dll"), mods.join("current.dll")]
  );
}

#[test]
fn groups_ambiguous_and_unmatched_duplicates_by_name() {
  let temp = tempfile::tempdir().unwrap();
  let mods = temp.path().join("Mods");
  fs::create_dir(&mods).unwrap();
  let names = ["Conflict Fixture", "Unlisted Fixture"];
  for name in names {
    let mut dll = decode_compiler_fixture();
    replace_once(&mut dll, b"Compiled Fixture", name.as_bytes());
    for index in 1..=2 {
      fs::write(mods.join(format!("{name}-{index}.dll")), &dll).unwrap();
    }
  }

  let report = discover_installed_mods(temp.path(), &fixture_catalogue());
  assert_eq!(report.conflicts.len(), names.len());
  for (conflict, name) in report.conflicts.iter().zip(names) {
    assert_eq!(conflict.name, name);
    assert_eq!(
      conflict.paths,
      [1, 2].map(|i| mods.join(format!("{name}-{i}.dll")))
    );
  }
}

#[test]
fn duplicated_catalogue_id_is_ambiguous_even_if_only_one_name_matches() {
  let temp = tempfile::tempdir().unwrap();
  let mods = temp.path().join("Mods");
  fs::create_dir(&mods).unwrap();
  fs::write(mods.join("fixture.dll"), decode_compiler_fixture()).unwrap();
  let mut catalogue = fixture_catalogue();
  let mut other = catalogue[1].clone();
  other.id = 10;
  catalogue.push(other);
  let report = discover_installed_mods(temp.path(), &catalogue);
  let InstalledModInspection::Recognised(found) = &report.files[0].inspection else {
    panic!("expected recognised metadata");
  };
  assert_eq!(found.catalogue_id, None);
  assert_eq!(
    found.catalogue_match,
    CatalogueMatch::Ambiguous { ids: vec![10] }
  );
}

#[cfg(unix)]
#[test]
fn unreadable_directory_is_reported_as_a_location_issue() {
  use std::os::unix::fs::PermissionsExt;
  let temp = tempfile::tempdir().unwrap();
  let mods = temp.path().join("Mods");
  fs::create_dir(&mods).unwrap();
  fs::set_permissions(&mods, fs::Permissions::from_mode(0o000)).unwrap();
  let denied = fs::read_dir(&mods).is_err();
  let report = discover_installed_mods(temp.path(), &[]);
  fs::set_permissions(&mods, fs::Permissions::from_mode(0o700)).unwrap();
  if denied {
    assert!(report.files.is_empty());
    assert!(report.missing_locations.iter().any(|issue| {
      issue.location == InstalledDllLocation::Mods && issue.kind == MissingLocationKind::Unreadable
    }));
  } else {
    eprintln!("permission check skipped: current user can bypass directory permissions");
  }
}
