use chillmelon_core::*;
use std::time::UNIX_EPOCH;

fn fixture() -> CatalogueSnapshot {
  CatalogueSnapshot {
    mods: parse_mod_catalogue(include_str!("fixtures/catalogue-valid.json")).unwrap(),
    last_successful_refresh: UNIX_EPOCH,
  }
}

fn discovery() -> InstalledModDiscoveryReport {
  InstalledModDiscoveryReport {
    files: vec![InstalledModFile {
      path: "Mods/example.dll".into(),
      location: InstalledDllLocation::Mods,
      inspection: InstalledModInspection::Recognised(RecognisedInstalledMod {
        metadata: vec![MelonMetadata {
          name: "Example Alias".into(),
          version: "1.2.3".into(),
          author: "Example".into(),
        }],
        catalogue_id: Some(42),
        catalogue_match: CatalogueMatch::Unique { id: 42 },
      }),
    }],
    conflicts: vec![],
    missing_locations: vec![],
  }
}

#[test]
fn location_and_status_are_independent_even_for_duplicates() {
  use InstalledDllLocation::*;
  let mut scan = discovery();
  for location in [
    ModsBroken,
    ModsRetired,
    Plugins,
    PluginsBroken,
    PluginsRetired,
  ] {
    let mut file = scan.files[0].clone();
    file.location = location;
    file.path = format!("{location:?}/other.dll").into();
    scan.files.push(file);
  }
  scan.conflicts.push(InstalledModConflict {
    name: "Example Alias".into(),
    paths: scan.files.iter().map(|file| file.path.clone()).collect(),
  });
  use ApprovalStatus::*;
  for status in [Good, Broken, Retired, Missing, Unknown(77)] {
    let mut snapshot = fixture();
    snapshot.mods[0].versions[0].approval_status = status;
    let source = CatalogueRefreshState::Fresh(snapshot);
    let report = mod_state(&scan, &source);
    assert_eq!(report.conflicts, scan.conflicts);
    assert_eq!(report.files.len(), 6);
    assert!(report.catalogue_only.is_empty());
    for (row, file) in report.files.iter().zip(&scan.files) {
      assert_eq!(row.file, file);
      assert_eq!(row.status, Some(status));
    }
  }
}

#[test]
fn unsupported_versions_and_multiple_releases_have_no_assumed_order() {
  use VersionRelationship::*;
  let scan = discovery();
  for (version, expected) in [
    ("1.2.10", UpdateAvailable),
    ("1.2.3", UpToDate),
    ("1.2.0", InstalledNewer),
    ("1.2", Unknown),
    ("1.2.3-beta", Unknown),
    ("01.2.3", Unknown),
    ("", Unknown),
  ] {
    let mut snapshot = fixture();
    snapshot.mods[0].versions[0].mod_version = version.into();
    let source = CatalogueRefreshState::Fresh(snapshot);
    let report = mod_state(&scan, &source);
    assert_eq!(report.files[0].relationship, expected);
    assert_eq!(
      report.files[0].entry.unwrap().versions[0].mod_version,
      version
    );
  }
  let mut snapshot = fixture();
  let mut other = snapshot.mods[0].versions[0].clone();
  other.approval_status = ApprovalStatus::Broken;
  other.mod_version = "9.0.0".into();
  snapshot.mods[0].versions.push(other);
  let source = CatalogueRefreshState::Fresh(snapshot);
  let report = mod_state(&scan, &source);
  assert_eq!(report.files[0].relationship, Unknown);
  assert_eq!(report.files[0].status, None);
}

#[test]
fn unresolved_files_do_not_claim_entries() {
  let mut scan = discovery();
  let mut snapshot = fixture();
  let mut other = snapshot.mods[0].clone();
  other.id = 43;
  snapshot.mods.push(other);
  let source = CatalogueRefreshState::Fresh(snapshot);
  let mut unknown = scan.files[0].clone();
  if let InstalledModInspection::Recognised(found) = &mut unknown.inspection {
    found.metadata[0].name = "Unknown".into();
  }
  unknown.path = "Mods/unknown.dll".into();
  scan.files.push(unknown);
  scan.files.push(InstalledModFile {
    path: "Mods/bad.dll".into(),
    location: InstalledDllLocation::Mods,
    inspection: InstalledModInspection::Unreadable {
      error: "denied".into(),
    },
  });
  let report = mod_state(&scan, &source);
  assert_eq!(
    report.files[0].identification,
    Some(CatalogueMatch::Ambiguous { ids: vec![42, 43] })
  );
  assert_eq!(
    report.files[1].identification,
    Some(CatalogueMatch::Unmatched)
  );
  assert_eq!(report.files[2].file, &scan.files[2]);
  assert!(report.files.iter().all(|row| row.entry.is_none()));
  assert_eq!(report.catalogue_only.len(), 2);
  assert!(
    report
      .catalogue_only
      .iter()
      .all(|row| row.ambiguous_candidate)
  );
  scan.files.clear();
  assert!(!mod_state(&scan, &source).catalogue_only[0].ambiguous_candidate);
}

#[test]
fn stale_is_visible_and_unavailable_preserves_errors() {
  let scan = discovery();
  let mut snapshot = fixture();
  snapshot.mods[0].versions[0].mod_version = "2.0.0".into();
  let source = CatalogueRefreshState::Stale {
    snapshot,
    refresh_error: CatalogueRefreshError::Superseded,
  };
  let report = mod_state(&scan, &source);
  assert!(
    matches!(report.source, CatalogueRefreshState::Stale { snapshot, .. } if snapshot.last_successful_refresh == UNIX_EPOCH)
  );
  assert_eq!(report.files[0].relationship, VersionRelationship::Unknown);
  assert_eq!(report.files[0].status, Some(ApprovalStatus::Good));
  let source = CatalogueRefreshState::Unavailable {
    refresh_error: CatalogueRefreshError::Superseded,
    cache_error: None,
  };
  let report = mod_state(&scan, &source);
  assert!(matches!(
    report.source,
    CatalogueRefreshState::Unavailable { .. }
  ));
  assert!(report.files[0].identification.is_none());
}

#[test]
fn repeated_ids_and_multiple_metadata_records_never_select_a_version() {
  let mut scan = discovery();
  let mut snapshot = fixture();
  snapshot.mods.push(snapshot.mods[0].clone());
  let source = CatalogueRefreshState::Fresh(snapshot);
  let report = mod_state(&scan, &source);
  assert!(report.files[0].entry.is_none());
  assert_eq!(report.catalogue_only.len(), 2);
  assert!(
    report
      .catalogue_only
      .iter()
      .all(|row| row.ambiguous_candidate)
  );

  if let InstalledModInspection::Recognised(found) = &mut scan.files[0].inspection {
    let mut other = found.metadata[0].clone();
    other.version = "nightly".into();
    found.metadata.push(other);
  }
  let source = CatalogueRefreshState::Fresh(fixture());
  let report = mod_state(&scan, &source);
  assert_eq!(report.files[0].relationship, VersionRelationship::Unknown);
  assert_eq!(report.files[0].status, Some(ApprovalStatus::Good));
}

fn alias_scan(previous_id: i64) -> InstalledModDiscoveryReport {
  let mut scan = discovery();
  let mut second = scan.files[0].clone();
  second.path = "Plugins/old.dll".into();
  second.location = InstalledDllLocation::Plugins;
  if let InstalledModInspection::Recognised(found) = &mut second.inspection {
    found.metadata[0].name = "Old Alias".into();
    found.catalogue_id = Some(previous_id);
    found.catalogue_match = CatalogueMatch::Unique { id: previous_id };
  }
  scan.files.push(second);
  scan
}

#[test]
fn newly_shared_alias_identity_creates_a_conflict_and_keeps_errors() {
  let mut scan = alias_scan(43);
  scan.files.push(InstalledModFile {
    path: "Mods/bad.dll".into(),
    location: InstalledDllLocation::Mods,
    inspection: InstalledModInspection::Unreadable {
      error: "denied".into(),
    },
  });
  scan.missing_locations.push(MissingLocationIssue {
    location: InstalledDllLocation::ModsBroken,
    path: "Mods/Broken".into(),
    kind: MissingLocationKind::Unreadable,
  });
  let mut snapshot = fixture();
  snapshot.mods[0].aliases.push("Old Alias".into());
  let source = CatalogueRefreshState::Fresh(snapshot);
  let report = mod_state(&scan, &source);
  assert_eq!(
    report.conflicts,
    vec![InstalledModConflict {
      name: "Example Alias".into(),
      paths: vec!["Mods/example.dll".into(), "Plugins/old.dll".into()],
    }]
  );
  assert_eq!(report.missing_locations, scan.missing_locations);
  assert!(report.files.iter().map(|row| row.file).eq(&scan.files));
  assert!(scan.conflicts.is_empty());
}

#[test]
fn aliases_now_matching_distinct_entries_lose_the_old_conflict() {
  let mut scan = alias_scan(42);
  scan.conflicts.push(InstalledModConflict {
    name: "Example Alias".into(),
    paths: scan.files.iter().map(|file| file.path.clone()).collect(),
  });
  let mut snapshot = fixture();
  let mut other = snapshot.mods[0].clone();
  other.id = 43;
  other.aliases = vec!["Old Alias".into()];
  snapshot.mods.push(other);
  let source = CatalogueRefreshState::Fresh(snapshot);
  let report = mod_state(&scan, &source);
  assert_eq!(report.files[1].entry.unwrap().id, 43);
  assert!(report.conflicts.is_empty());
  assert_eq!(scan.conflicts.len(), 1);
}

#[test]
fn ambiguous_multi_metadata_file_still_conflicts_with_unique_name() {
  let mut scan = discovery();
  let mut ambiguous = scan.files[0].clone();
  ambiguous.path = "Mods/multiple.dll".into();
  if let InstalledModInspection::Recognised(found) = &mut ambiguous.inspection {
    found.metadata.push(MelonMetadata {
      name: "Other Mod".into(),
      version: "1.0.0".into(),
      author: "Example".into(),
    });
  }
  scan.files.push(ambiguous);
  let mut snapshot = fixture();
  let mut other = snapshot.mods[0].clone();
  other.id = 43;
  other.aliases = vec!["Other Mod".into()];
  other.versions[0].name = "Other Mod".into();
  snapshot.mods.push(other);
  let source = CatalogueRefreshState::Fresh(snapshot);
  let report = mod_state(&scan, &source);
  assert!(report.conflicts.iter().any(|conflict| {
    conflict.name == "Example Alias"
      && conflict.paths
        == [
          std::path::PathBuf::from("Mods/example.dll"),
          "Mods/multiple.dll".into(),
        ]
  }));
}
