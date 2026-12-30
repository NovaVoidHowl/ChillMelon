use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use icu_casemap::CaseMapper;
use serde::Deserialize;
use uuid::Uuid;

/// Desktop appearance preference shared by configuration readers.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
  #[default]
  System,
  Light,
  Dark,
}

/// A validated configuration read from a version 1 YAML file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configuration {
  pub(crate) theme: ThemeChoice,
  catalogue_cache_directory: Option<PathBuf>,
  pub(crate) installations: Vec<Installation>,
  pub(crate) selected_installation: Option<Uuid>,
}

impl Configuration {
  pub fn theme(&self) -> ThemeChoice {
    self.theme
  }

  pub fn catalogue_cache_directory(&self) -> Option<&Path> {
    self.catalogue_cache_directory.as_deref()
  }

  pub fn installations(&self) -> &[Installation] {
    &self.installations
  }

  /// Match a saved name using the same rules as configuration validation.
  pub fn installation_by_name(&self, name: &str) -> Option<&Installation> {
    let mapper = CaseMapper::new();
    let key = mapper.fold_string(name.trim());
    self
      .installations
      .iter()
      .find(|item| mapper.fold_string(item.name()) == key)
  }

  pub fn selected_installation(&self) -> Option<Uuid> {
    self.selected_installation
  }
}

/// A saved installation. Its path must be revalidated before use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
  pub(crate) id: Uuid,
  pub(crate) name: String,
  pub(crate) path: PathBuf,
}

impl Installation {
  pub fn id(&self) -> Uuid {
    self.id
  }

  pub fn name(&self) -> &str {
    &self.name
  }

  pub fn path(&self) -> &Path {
    &self.path
  }
}

/// An error reading or validating the user's configuration.
#[derive(Debug)]
pub enum ConfigurationError {
  Missing {
    path: PathBuf,
  },
  Io {
    path: PathBuf,
    source: io::Error,
  },
  Yaml {
    path: PathBuf,
    source: Box<serde_saphyr::Error>,
  },
  UnsupportedVersion {
    path: PathBuf,
    version: u64,
  },
  Invalid {
    path: PathBuf,
    detail: String,
  },
}

impl fmt::Display for ConfigurationError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Missing { path } => write!(
        formatter,
        "configuration is missing at {}; explicit setup is needed",
        path.display()
      ),
      Self::Io { path, source } => {
        write!(
          formatter,
          "cannot read configuration {}: {source}",
          path.display()
        )
      }
      Self::Yaml { path, source } => {
        write!(
          formatter,
          "cannot parse configuration {}: {source}",
          path.display()
        )
      }
      Self::UnsupportedVersion { path, version } => write!(
        formatter,
        "unsupported configuration version {version} in {}",
        path.display()
      ),
      Self::Invalid { path, detail } => {
        write!(
          formatter,
          "invalid configuration {}: {detail}",
          path.display()
        )
      }
    }
  }
}

impl Error for ConfigurationError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Io { source, .. } => Some(source),
      Self::Yaml { source, .. } => Some(source.as_ref()),
      _ => None,
    }
  }
}

#[derive(Deserialize)]
struct Version {
  version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfiguration {
  #[serde(default)]
  theme: ThemeChoice,
  catalogue_cache_directory: Option<PathBuf>,
  version: u64,
  installations: Vec<RawInstallation>,
  selected_installation: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstallation {
  id: String,
  name: String,
  path: PathBuf,
}

/// Read and validate a configuration under a shared lock.
///
/// An existing configuration's parent may receive a `config.lock` file.
/// A missing configuration and its parent directory are not created.
pub fn load_configuration(path: impl AsRef<Path>) -> Result<Configuration, ConfigurationError> {
  let path = path.as_ref();
  let absolute =
    crate::configuration_store::absolute_path(path).map_err(|source| read_error(path, source))?;
  let path = absolute.as_path();
  let _directory = crate::configuration_store::require_path(path)?;
  let directory = path
    .parent()
    .filter(|parent| !parent.as_os_str().is_empty())
    .unwrap_or(Path::new("."));
  let lock_path = directory.join("config.lock");
  let _lock = crate::configuration_store::acquire_lock(directory, false).map_err(|source| {
    ConfigurationError::Io {
      path: lock_path,
      source,
    }
  })?;
  let contents =
    crate::configuration_store::read_checked(path).map_err(|source| read_error(path, source))?;
  parse_configuration(path, &contents)
}

pub(crate) fn read_error(path: &Path, source: io::Error) -> ConfigurationError {
  if source.kind() == io::ErrorKind::NotFound {
    ConfigurationError::Missing {
      path: path.to_path_buf(),
    }
  } else {
    ConfigurationError::Io {
      path: path.to_path_buf(),
      source,
    }
  }
}

pub(crate) fn parse_configuration(
  path: &Path,
  contents: &str,
) -> Result<Configuration, ConfigurationError> {
  let yaml_error = |source| ConfigurationError::Yaml {
    path: path.to_path_buf(),
    source: Box::new(source),
  };
  let version: Version = serde_saphyr::from_str(contents).map_err(yaml_error)?;
  if version.version != 1 {
    return Err(ConfigurationError::UnsupportedVersion {
      path: path.to_path_buf(),
      version: version.version,
    });
  }
  let raw: RawConfiguration = serde_saphyr::from_str(contents).map_err(yaml_error)?;
  debug_assert_eq!(raw.version, 1);
  validate(path, raw)
}

fn validate(path: &Path, raw: RawConfiguration) -> Result<Configuration, ConfigurationError> {
  let invalid = |detail: String| ConfigurationError::Invalid {
    path: path.to_path_buf(),
    detail,
  };
  let parse_id = |value: &str| {
    Uuid::parse_str(value).map_err(|source| invalid(format!("invalid UUID '{value}': {source}")))
  };
  let mut ids = HashSet::new();
  let mut names = HashSet::new();
  let mut installations = Vec::with_capacity(raw.installations.len());
  let case_mapper = CaseMapper::new();
  for item in raw.installations {
    let id = parse_id(&item.id)?;
    if !ids.insert(id) {
      return Err(invalid(format!("duplicate installation ID: {id}")));
    }
    let name = item.name.trim().to_owned();
    if name.is_empty() {
      return Err(invalid(format!("empty installation name for {id}")));
    }
    if !names.insert(case_mapper.fold_string(&name).into_owned()) {
      return Err(invalid(format!("duplicate installation name: {name}")));
    }
    if item.path.as_os_str().is_empty() {
      return Err(invalid(format!("empty installation path for {id}")));
    }
    if !item.path.is_absolute() {
      return Err(invalid(format!(
        "installation path must be absolute for {id}"
      )));
    }
    installations.push(Installation {
      id,
      name,
      path: item.path,
    });
  }
  let selected_installation = raw
    .selected_installation
    .as_deref()
    .map(parse_id)
    .transpose()?;
  if let Some(selected) = selected_installation
    && !ids.contains(&selected)
  {
    return Err(invalid(format!(
      "selected installation {selected} does not exist"
    )));
  }
  if let Some(directory) = &raw.catalogue_cache_directory
    && !directory.is_absolute()
  {
    return Err(invalid("catalogue_cache_directory must be absolute".into()));
  }
  Ok(Configuration {
    theme: raw.theme,
    catalogue_cache_directory: raw.catalogue_cache_directory,
    installations,
    selected_installation,
  })
}
