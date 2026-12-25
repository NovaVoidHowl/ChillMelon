use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::installed_mods::{CatalogueIndex, detect_conflicts};
use crate::{
  ApprovalStatus, CatalogueMatch, CatalogueMod, CatalogueRefreshState, InstalledModConflict,
  InstalledModDiscoveryReport, InstalledModFile, InstalledModInspection, MelonMetadata,
  MissingLocationIssue,
};

/// A read-only view retaining scan issues, conflicts, freshness, timestamps and errors.
#[derive(Debug)]
pub struct ModStateReport<'a> {
  /// Grouped by current unique catalogue ID, falling back to exact metadata names.
  pub conflicts: Vec<InstalledModConflict>,
  pub missing_locations: &'a [MissingLocationIssue],
  pub source: &'a CatalogueRefreshState,
  pub files: Vec<FileState<'a>>,
  pub catalogue_only: Vec<CatalogueOnly<'a>>,
}

/// An entry with no uniquely identified installation in this scan.
#[derive(Debug)]
pub struct CatalogueOnly<'a> {
  pub entry: &'a CatalogueMod,
  pub status: Option<ApprovalStatus>,
  /// A possible match must not be presented as definitely absent.
  pub ambiguous_candidate: bool,
}

#[derive(Debug)]
pub struct FileState<'a> {
  /// Original location, inspection details and verbatim metadata.
  pub file: &'a InstalledModFile,
  /// Match against this snapshot. Absent for inspection failures or unavailable data.
  pub identification: Option<CatalogueMatch>,
  pub entry: Option<&'a CatalogueMod>,
  /// None when no single status can be established. Missing and unknown codes are preserved.
  pub status: Option<ApprovalStatus>,
  pub relationship: VersionRelationship,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VersionRelationship {
  UpToDate,
  UpdateAvailable,
  InstalledNewer,
  Unknown,
}

/// Re-evaluate names because discovery may predate the supplied refresh.
pub fn mod_state<'a>(
  discovery: &'a InstalledModDiscoveryReport,
  source: &'a CatalogueRefreshState,
) -> ModStateReport<'a> {
  let catalogue = match source {
    CatalogueRefreshState::Fresh(snapshot) | CatalogueRefreshState::Stale { snapshot, .. } => {
      Some(snapshot.mods.as_slice())
    }
    CatalogueRefreshState::Unavailable { .. } => None,
  };
  let entries = catalogue.unwrap_or_default();
  let catalogue_index = catalogue.map(CatalogueIndex::new);
  let mut by_id = BTreeMap::new();
  for entry in entries {
    // Repeated IDs cannot identify a single entry.
    by_id
      .entry(entry.id)
      .and_modify(|value| *value = None)
      .or_insert(Some(entry));
  }

  let mut installed = BTreeSet::new();
  let mut candidates = BTreeSet::new();
  let mut files = Vec::new();
  for file in &discovery.files {
    let metadata = match &file.inspection {
      InstalledModInspection::Recognised(found) => Some(found.metadata.as_slice()),
      _ => None,
    };
    let mut identification = catalogue_index
      .as_ref()
      .zip(metadata)
      .map(|(index, items)| index.match_metadata(items));
    let entry = match &identification {
      Some(CatalogueMatch::Unique { id }) => {
        if let Some(&Some(entry)) = by_id.get(id) {
          installed.insert(*id);
          Some(entry)
        } else {
          candidates.insert(*id);
          identification = Some(CatalogueMatch::Ambiguous { ids: vec![*id] });
          None
        }
      }
      Some(CatalogueMatch::Ambiguous { ids }) => {
        candidates.extend(ids.iter().copied());
        None
      }
      _ => None,
    };
    let relationship = match (source, metadata, entry) {
      (CatalogueRefreshState::Fresh(_), Some([item]), Some(entry)) => compare(item, entry),
      _ => VersionRelationship::Unknown,
    };
    files.push(FileState {
      file,
      identification,
      entry,
      status: entry.and_then(status),
      relationship,
    });
  }
  let catalogue_only = entries
    .iter()
    .filter(|entry| !installed.contains(&entry.id))
    .map(|entry| CatalogueOnly {
      entry,
      status: status(entry),
      ambiguous_candidate: candidates.contains(&entry.id),
    })
    .collect();
  ModStateReport {
    conflicts: detect_conflicts(
      files
        .iter()
        .map(|row| (row.file, row.entry.map(|entry| entry.id))),
    ),
    missing_locations: &discovery.missing_locations,
    source,
    files,
    catalogue_only,
  }
}

fn status(entry: &CatalogueMod) -> Option<ApprovalStatus> {
  let first = entry.versions.first()?.approval_status;
  entry
    .versions
    .iter()
    .all(|v| v.approval_status == first)
    .then_some(first)
}

fn compare(item: &MelonMetadata, entry: &CatalogueMod) -> VersionRelationship {
  let [version] = entry.versions.as_slice() else {
    return VersionRelationship::Unknown;
  };
  match numeric(&item.version).zip(numeric(&version.mod_version)) {
    Some((local, remote)) => match local.cmp(&remote) {
      Ordering::Less => VersionRelationship::UpdateAvailable,
      Ordering::Equal => VersionRelationship::UpToDate,
      Ordering::Greater => VersionRelationship::InstalledNewer,
    },
    None => VersionRelationship::Unknown,
  }
}

// Only the plain major.minor.patch subset of semantic versions.
fn numeric(value: &str) -> Option<[u64; 3]> {
  let mut parts = value.split('.');
  let mut result = [0; 3];
  for number in &mut result {
    let part = parts.next()?;
    if (part.len() > 1 && part.starts_with('0')) || !part.bytes().all(|b| b.is_ascii_digit()) {
      return None;
    }
    *number = part.parse().ok()?;
  }
  parts.next().is_none().then_some(result)
}
