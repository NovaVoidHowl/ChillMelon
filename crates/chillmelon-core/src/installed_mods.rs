use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::{CatalogueMod, MelonMetadata, MelonMetadataError, read_melon_metadata_file};

const MELON_ATTRIBUTE_MISSING: &str = "no supported MelonLoader attributes";

/// One standard DLL search location under a ChilloutVR installation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum InstalledDllLocation {
  Mods,
  ModsBroken,
  ModsRetired,
  Plugins,
  PluginsBroken,
  PluginsRetired,
}

impl InstalledDllLocation {
  fn relative_path(self) -> &'static str {
    match self {
      Self::Mods => "Mods",
      Self::ModsBroken => "Mods/Broken",
      Self::ModsRetired => "Mods/Retired",
      Self::Plugins => "Plugins",
      Self::PluginsBroken => "Plugins/Broken",
      Self::PluginsRetired => "Plugins/Retired",
    }
  }
}

const STANDARD_LOCATIONS: [InstalledDllLocation; 6] = [
  InstalledDllLocation::Mods,
  InstalledDllLocation::ModsBroken,
  InstalledDllLocation::ModsRetired,
  InstalledDllLocation::Plugins,
  InstalledDllLocation::PluginsBroken,
  InstalledDllLocation::PluginsRetired,
];

/// A discovered issue with one standard search location.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MissingLocationIssue {
  pub location: InstalledDllLocation,
  pub path: PathBuf,
  pub kind: MissingLocationKind,
}

/// A standard location could not be scanned as expected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MissingLocationKind {
  Missing,
  NotDirectory,
  Unreadable,
}

/// One discovered DLL and the inspection outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledModFile {
  pub path: PathBuf,
  pub location: InstalledDllLocation,
  pub inspection: InstalledModInspection,
}

/// Read-only discovery results for one installation root.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledModDiscoveryReport {
  pub files: Vec<InstalledModFile>,
  pub conflicts: Vec<InstalledModConflict>,
  pub missing_locations: Vec<MissingLocationIssue>,
}

/// Potentially duplicate discovered mods that appear to represent the same mod.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledModConflict {
  pub name: String,
  pub paths: Vec<PathBuf>,
}

/// Static inspection outcome for one discovered DLL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InstalledModInspection {
  Recognised(RecognisedInstalledMod),
  Unreadable { error: String },
  Malformed { error: String },
  Unsupported { error: String },
}

/// Supported metadata extracted from one discovered DLL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognisedInstalledMod {
  pub metadata: Vec<MelonMetadata>,
  pub catalogue_id: Option<i64>,
  pub catalogue_match: CatalogueMatch,
}

/// Name-based catalogue matching result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CatalogueMatch {
  Unique { id: i64 },
  Unmatched,
  Ambiguous { ids: Vec<i64> },
}

/// Discover and inspect installed mod DLLs from standard locations without writing files.
pub fn discover_installed_mods(
  game_root: impl AsRef<Path>,
  catalogue: &[CatalogueMod],
) -> InstalledModDiscoveryReport {
  let game_root = game_root.as_ref();
  let mut files = Vec::new();
  let mut missing_locations = Vec::new();
  let catalogue = CatalogueIndex::new(catalogue);

  for location in STANDARD_LOCATIONS {
    let root = game_root.join(location.relative_path());
    let metadata = match fs::metadata(&root) {
      Ok(metadata) => metadata,
      Err(source) => {
        missing_locations.push(MissingLocationIssue {
          location,
          path: root,
          kind: classify_location_io(&source),
        });
        continue;
      }
    };
    if !metadata.is_dir() {
      missing_locations.push(MissingLocationIssue {
        location,
        path: root,
        kind: MissingLocationKind::NotDirectory,
      });
      continue;
    }
    discover_location_files(
      &root,
      location,
      &catalogue,
      &mut files,
      &mut missing_locations,
    );
  }

  files.sort_by(|left, right| left.path.cmp(&right.path));
  let conflicts = detect_conflicts(files.iter().map(|file| {
    let id = match &file.inspection {
      InstalledModInspection::Recognised(found) => found.catalogue_id,
      _ => None,
    };
    (file, id)
  }));
  missing_locations.sort_by(|left, right| {
    left
      .location
      .cmp(&right.location)
      .then_with(|| left.path.cmp(&right.path))
  });

  InstalledModDiscoveryReport {
    files,
    conflicts,
    missing_locations,
  }
}

pub(crate) fn detect_conflicts<'a>(
  files: impl IntoIterator<Item = (&'a InstalledModFile, Option<i64>)>,
) -> Vec<InstalledModConflict> {
  #[derive(Eq, Ord, PartialEq, PartialOrd)]
  enum Identity<'a> {
    Catalogue(i64),
    Name(&'a str),
  }

  let mut groups = BTreeMap::new();
  for (file, catalogue_id) in files {
    let InstalledModInspection::Recognised(recognised) = &file.inspection else {
      continue;
    };
    for metadata in &recognised.metadata {
      let name = metadata.name.as_str();
      let identities =
        std::iter::once(Identity::Name(name)).chain(catalogue_id.map(Identity::Catalogue));
      for identity in identities {
        let (label, paths) = groups
          .entry(identity)
          .or_insert_with(|| (name, BTreeSet::new()));
        *label = name.min(*label);
        paths.insert(&file.path);
      }
    }
  }

  let mut unique = BTreeMap::<Vec<PathBuf>, &str>::new();
  for (name, paths) in groups.into_values().filter(|(_, paths)| paths.len() > 1) {
    let paths = paths.into_iter().cloned().collect();
    unique
      .entry(paths)
      .and_modify(|label| *label = name.min(*label))
      .or_insert(name);
  }
  let mut conflicts: Vec<_> = unique
    .into_iter()
    .map(|(paths, name)| InstalledModConflict {
      name: name.to_owned(),
      paths,
    })
    .collect();
  conflicts.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.paths.cmp(&b.paths)));
  conflicts
}

fn discover_location_files(
  root: &Path,
  location: InstalledDllLocation,
  catalogue: &CatalogueIndex<'_>,
  files: &mut Vec<InstalledModFile>,
  missing_locations: &mut Vec<MissingLocationIssue>,
) {
  let entries = match fs::read_dir(root) {
    Ok(entries) => entries,
    Err(source) => {
      missing_locations.push(MissingLocationIssue {
        path: root.to_path_buf(),
        location,
        kind: classify_location_io(&source),
      });
      return;
    }
  };
  scan_entries(entries, root, location, catalogue, files, missing_locations);
}

fn scan_entries(
  entries: impl IntoIterator<Item = io::Result<fs::DirEntry>>,
  root: &Path,
  location: InstalledDllLocation,
  catalogue: &CatalogueIndex<'_>,
  files: &mut Vec<InstalledModFile>,
  missing_locations: &mut Vec<MissingLocationIssue>,
) {
  for entry in entries {
    let entry = match entry {
      Ok(entry) => entry,
      Err(_) => {
        if !missing_locations
          .iter()
          .any(|issue| issue.location == location)
        {
          missing_locations.push(MissingLocationIssue {
            path: root.to_path_buf(),
            location,
            kind: MissingLocationKind::Unreadable,
          });
        }
        continue;
      }
    };
    if let Some(file) = inspect_candidate(entry.path(), location, catalogue, || entry.file_type()) {
      files.push(file);
    }
  }
}

fn inspect_candidate(
  path: PathBuf,
  location: InstalledDllLocation,
  catalogue: &CatalogueIndex<'_>,
  file_type: impl FnOnce() -> io::Result<fs::FileType>,
) -> Option<InstalledModFile> {
  if !is_dll_path(&path) {
    return None;
  }
  let inspection = match file_type() {
    Ok(kind) if kind.is_file() => inspect_mod_dll(path.clone(), catalogue),
    Ok(_) => return None,
    Err(source) => InstalledModInspection::Unreadable {
      error: source.to_string(),
    },
  };
  Some(InstalledModFile {
    path,
    location,
    inspection,
  })
}

fn inspect_mod_dll(path: PathBuf, catalogue: &CatalogueIndex<'_>) -> InstalledModInspection {
  let file = match File::open(&path) {
    Ok(file) => file,
    Err(source) => {
      return InstalledModInspection::Unreadable {
        error: source.to_string(),
      };
    }
  };
  match read_melon_metadata_file(&path, file) {
    Ok(metadata) => {
      if metadata.is_empty() {
        return InstalledModInspection::Unsupported {
          error: MELON_ATTRIBUTE_MISSING.to_owned(),
        };
      }
      let catalogue_match = catalogue.match_metadata(&metadata);
      let catalogue_id = match &catalogue_match {
        CatalogueMatch::Unique { id } => Some(*id),
        CatalogueMatch::Unmatched | CatalogueMatch::Ambiguous { .. } => None,
      };
      InstalledModInspection::Recognised(RecognisedInstalledMod {
        metadata,
        catalogue_id,
        catalogue_match,
      })
    }
    Err(error) => classify_metadata_error(error),
  }
}

fn classify_metadata_error(error: MelonMetadataError) -> InstalledModInspection {
  match error {
    MelonMetadataError::Malformed(reason) => InstalledModInspection::Malformed {
      error: reason.to_owned(),
    },
    MelonMetadataError::Unsupported(reason) => InstalledModInspection::Unsupported {
      error: reason.to_owned(),
    },
    MelonMetadataError::Limit(reason) => InstalledModInspection::Unsupported {
      error: reason.to_owned(),
    },
    MelonMetadataError::NotRegularFile { path } => InstalledModInspection::Unsupported {
      error: format!("not a regular file: {}", path.display()),
    },
    MelonMetadataError::Io(source) => InstalledModInspection::Unreadable {
      error: source.to_string(),
    },
    MelonMetadataError::FileIo { path, source } => InstalledModInspection::Unreadable {
      error: format!("cannot read {}: {source}", path.display()),
    },
  }
}

pub(crate) struct CatalogueIndex<'a> {
  names: BTreeMap<&'a str, BTreeSet<i64>>,
  duplicated_ids: BTreeSet<i64>,
}

impl<'a> CatalogueIndex<'a> {
  pub(crate) fn new(catalogue: &'a [CatalogueMod]) -> Self {
    let mut names = BTreeMap::<&str, BTreeSet<i64>>::new();
    let mut seen_ids = BTreeSet::new();
    let mut duplicated_ids = BTreeSet::new();
    for entry in catalogue {
      if !seen_ids.insert(entry.id) {
        duplicated_ids.insert(entry.id);
      }
      for name in entry
        .aliases
        .iter()
        .map(String::as_str)
        .chain(entry.versions.iter().map(|version| version.name.as_str()))
      {
        names.entry(name).or_default().insert(entry.id);
      }
    }
    Self {
      names,
      duplicated_ids,
    }
  }

  pub(crate) fn match_metadata(&self, metadata: &[MelonMetadata]) -> CatalogueMatch {
    let names: BTreeSet<_> = metadata.iter().map(|item| item.name.as_str()).collect();
    let mut ids = BTreeSet::new();
    for name in names {
      if let Some(matches) = self.names.get(name) {
        ids.extend(matches.iter().copied());
      }
    }
    let ids: Vec<_> = ids.into_iter().collect();
    match ids.as_slice() {
      [] => CatalogueMatch::Unmatched,
      [id] if !self.duplicated_ids.contains(id) => CatalogueMatch::Unique { id: *id },
      _ => CatalogueMatch::Ambiguous { ids },
    }
  }
}

fn classify_location_io(source: &io::Error) -> MissingLocationKind {
  if source.kind() == io::ErrorKind::NotFound {
    MissingLocationKind::Missing
  } else {
    MissingLocationKind::Unreadable
  }
}

fn is_dll_path(path: &Path) -> bool {
  path
    .extension()
    .and_then(|extension| extension.to_str())
    .map(|extension| extension.eq_ignore_ascii_case("dll"))
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn ignores_non_dlls_before_querying_file_type_and_reports_dll_errors() {
    let catalogue = CatalogueIndex::new(&[]);
    let location = InstalledDllLocation::Mods;
    let ignored = inspect_candidate("Mods/readme.txt".into(), location, &catalogue, || {
      panic!("non-DLL file types must not be queried")
    });
    assert!(ignored.is_none());

    let path = PathBuf::from("Mods/example.DLL");
    let file = inspect_candidate(path.clone(), location, &catalogue, || {
      Err(io::Error::other("cannot read file type"))
    })
    .unwrap();
    assert_eq!(file.path, path);
    assert_eq!(file.location, location);
    assert!(matches!(
      file.inspection,
      InstalledModInspection::Unreadable { error } if error.contains("cannot read file type")
    ));
  }

  #[test]
  fn iterator_errors_preserve_files_and_report_one_location_issue() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("example.dll");
    fs::write(&path, b"invalid fixture").unwrap();
    let entry = fs::read_dir(temp.path()).unwrap().next().unwrap();
    let entries = [
      Err(io::Error::other("first error")),
      entry,
      Err(io::Error::other("second error")),
    ];
    let mut files = Vec::new();
    let mut issues = Vec::new();
    scan_entries(
      entries,
      temp.path(),
      InstalledDllLocation::Mods,
      &CatalogueIndex::new(&[]),
      &mut files,
      &mut issues,
    );
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, path);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].kind, MissingLocationKind::Unreadable);
    assert_eq!(issues[0].location, InstalledDllLocation::Mods);
  }
}
