use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use steamlocate::{Library, SteamDir};

use crate::{GameDirectoryError, validate_game_directory};

const CHILLOUTVR_APP_ID: u32 = 661_130;

/// Valid installations and issues encountered while scanning Steam roots.
#[derive(Debug, Default)]
pub struct SteamDiscovery {
  pub installations: Vec<PathBuf>,
  pub issues: Vec<SteamDiscoveryIssue>,
}

/// An issue affecting one Steam root, library or game installation.
#[derive(Debug)]
pub enum SteamDiscoveryIssue {
  Steam {
    path: PathBuf,
    source: steamlocate::Error,
  },
  InvalidLibraryPath {
    path: PathBuf,
  },
  InvalidManifest {
    path: PathBuf,
    reason: &'static str,
  },
  InvalidInstallation {
    path: PathBuf,
    source: GameDirectoryError,
  },
  Canonicalise {
    path: PathBuf,
    source: io::Error,
  },
}

impl fmt::Display for SteamDiscoveryIssue {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Steam { path, source } => {
        write!(
          formatter,
          "cannot inspect Steam path {}: {source}",
          path.display()
        )
      }
      Self::InvalidLibraryPath { path } => {
        write!(
          formatter,
          "Steam library path is not absolute: {}",
          path.display()
        )
      }
      Self::InvalidManifest { path, reason } => {
        write!(
          formatter,
          "invalid Steam manifest {}: {reason}",
          path.display()
        )
      }
      Self::InvalidInstallation { path, source } => {
        write!(
          formatter,
          "invalid game installation {}: {source}",
          path.display()
        )
      }
      Self::Canonicalise { path, source } => {
        write!(
          formatter,
          "cannot resolve game path {}: {source}",
          path.display()
        )
      }
    }
  }
}

impl Error for SteamDiscoveryIssue {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Steam { source, .. } => Some(source),
      Self::InvalidInstallation { source, .. } => Some(source),
      Self::Canonicalise { source, .. } => Some(source),
      Self::InvalidLibraryPath { .. } | Self::InvalidManifest { .. } => None,
    }
  }
}

/// Locate Steam using the operating system and scan all detected installations.
///
/// An error locating Steam is returned directly. Scan issues are returned alongside
/// any valid installations. On Linux, `steamlocate` can omit inaccessible candidate
/// Steam roots, so an empty result does not guarantee that Steam is absent.
pub fn discover_steam_installations() -> Result<SteamDiscovery, steamlocate::Error> {
  let roots = steamlocate::locate_all()?;
  Ok(scan_roots(roots.into_iter().map(Ok)))
}

/// Scan explicit Steam directories, without consulting the operating system.
pub fn discover_steam_installations_from(roots: &[PathBuf]) -> SteamDiscovery {
  scan_roots(roots.iter().map(|path| {
    SteamDir::from_dir(path).map_err(|source| SteamDiscoveryIssue::Steam {
      path: path.clone(),
      source,
    })
  }))
}

fn scan_roots(
  roots: impl IntoIterator<Item = Result<SteamDir, SteamDiscoveryIssue>>,
) -> SteamDiscovery {
  let mut result = SteamDiscovery::default();
  let mut seen = HashSet::new();
  for root in roots {
    let root = match root {
      Ok(root) => root,
      Err(issue) => {
        result.issues.push(issue);
        continue;
      }
    };
    let paths = match root.library_paths() {
      Ok(paths) => paths,
      Err(source) => {
        result.issues.push(SteamDiscoveryIssue::Steam {
          path: root.path().to_path_buf(),
          source,
        });
        continue;
      }
    };
    for path in paths {
      if !path.is_absolute() {
        result
          .issues
          .push(SteamDiscoveryIssue::InvalidLibraryPath { path });
        continue;
      }
      let library = match Library::from_dir(&path) {
        Ok(library) => library,
        Err(source) => {
          result
            .issues
            .push(SteamDiscoveryIssue::Steam { path, source });
          continue;
        }
      };
      let Some(app) = library.app(CHILLOUTVR_APP_ID) else {
        continue;
      };
      let manifest = path.join("steamapps").join("appmanifest_661130.acf");
      let app = match app {
        Ok(app) => app,
        Err(source) => {
          result.issues.push(SteamDiscoveryIssue::Steam {
            path: manifest,
            source,
          });
          continue;
        }
      };
      let reason = if app.app_id != CHILLOUTVR_APP_ID {
        Some("app ID does not match ChilloutVR")
      } else if !matches!(
        Path::new(&app.install_dir)
          .components()
          .collect::<Vec<_>>()
          .as_slice(),
        [Component::Normal(_)]
      ) {
        Some("installation directory must be a single directory name")
      } else {
        None
      };
      if let Some(reason) = reason {
        result.issues.push(SteamDiscoveryIssue::InvalidManifest {
          path: manifest,
          reason,
        });
        continue;
      }
      let game = library.resolve_app_dir(&app);
      if let Err(source) = validate_game_directory(&game) {
        result
          .issues
          .push(SteamDiscoveryIssue::InvalidInstallation { path: game, source });
        continue;
      }
      match fs::canonicalize(&game) {
        Ok(canonical) => {
          if seen.insert(canonical) {
            result.installations.push(game);
          }
        }
        Err(source) => result
          .issues
          .push(SteamDiscoveryIssue::Canonicalise { path: game, source }),
      }
    }
  }
  result
}
