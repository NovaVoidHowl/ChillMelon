#[cfg(test)]
#[path = "../../../tests/private.rs"]
pub mod private;

use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

mod catalogue;
mod configuration;
mod configuration_store;
mod installed_mods;
mod melon_metadata;
mod mod_state;
mod operation_store;
mod steam;
#[cfg(windows)]
mod windows_storage_acl;
#[cfg(windows)]
mod windows_storage_path;

pub use catalogue::{
  ApprovalStatus, CatalogueCacheError, CatalogueMod, CatalogueParseError, CatalogueRefreshError,
  CatalogueRefreshOutcome, CatalogueRefreshState, CatalogueSnapshot, CatalogueVersion,
  FlagListRefreshError, FlagListRefreshState, MOD_CATALOGUE_URL, MOD_FLAG_LIST_URL,
  RemoteFetchError, parse_mod_catalogue, read_catalogue_cache, refresh_catalogue,
  refresh_catalogue_with_fetcher_at, validate_cache_directory,
};
pub use configuration::{
  Configuration, ConfigurationError, Installation, ThemeChoice, load_configuration,
};
pub use configuration_store::{ConfigurationStore, ConfigurationStoreError};
pub use installed_mods::{
  CatalogueMatch, InstalledDllLocation, InstalledModConflict, InstalledModDiscoveryReport,
  InstalledModFile, InstalledModInspection, MissingLocationIssue, MissingLocationKind,
  RecognisedInstalledMod, discover_installed_mods,
};
pub use melon_metadata::{
  MelonMetadata, MelonMetadataError, extract_melon_metadata, read_melon_metadata,
  read_melon_metadata_file,
};
pub use mod_state::{CatalogueOnly, FileState, ModStateReport, VersionRelationship, mod_state};
#[cfg(windows)]
pub use operation_store::ConfirmDirectoryPermissionChange;
pub use operation_store::{ConfirmDatabaseInitialisation, OperationStore, OperationStoreError};
pub use steam::{
  SteamDiscovery, SteamDiscoveryIssue, discover_steam_installations,
  discover_steam_installations_from,
};

/// An error encountered while checking a possible ChilloutVR installation.
#[derive(Debug)]
pub enum GameDirectoryError {
  Missing {
    path: PathBuf,
  },
  InvalidType {
    path: PathBuf,
    expected: &'static str,
  },
  Io {
    path: PathBuf,
    source: io::Error,
  },
}

impl fmt::Display for GameDirectoryError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Missing { path } => write!(formatter, "required path is missing: {}", path.display()),
      Self::InvalidType { path, expected } => {
        write!(formatter, "expected {expected}: {}", path.display())
      }
      Self::Io { path, source } => write!(formatter, "cannot inspect {}: {source}", path.display()),
    }
  }
}

impl Error for GameDirectoryError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Io { source, .. } => Some(source),
      _ => None,
    }
  }
}

/// Check the minimum expected game paths without changing the installation.
///
/// Symbolic links are followed. A successful check does not establish that the
/// game files are authentic or complete.
pub fn validate_game_directory(path: impl AsRef<Path>) -> Result<(), GameDirectoryError> {
  let path = path.as_ref();
  check_type(path, "a directory", |metadata| metadata.is_dir())?;
  check_type(&path.join("ChilloutVR.exe"), "a file", |metadata| {
    metadata.is_file()
  })?;
  check_type(&path.join("ChilloutVR_Data"), "a directory", |metadata| {
    metadata.is_dir()
  })
}

fn check_type(
  path: &Path,
  expected: &'static str,
  matches: impl FnOnce(&fs::Metadata) -> bool,
) -> Result<(), GameDirectoryError> {
  let metadata = fs::metadata(path).map_err(|source| {
    if source.kind() == io::ErrorKind::NotFound {
      GameDirectoryError::Missing {
        path: path.to_path_buf(),
      }
    } else {
      GameDirectoryError::Io {
        path: path.to_path_buf(),
        source,
      }
    }
  })?;
  if matches(&metadata) {
    Ok(())
  } else {
    Err(GameDirectoryError::InvalidType {
      path: path.to_path_buf(),
      expected,
    })
  }
}
