use std::error::Error;
use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use uuid::Uuid;
use yaml_edit::{Mapping, YamlFile};

use crate::configuration::{
  Configuration, ConfigurationError, Installation, ThemeChoice, parse_configuration, read_error,
};
use crate::{GameDirectoryError, validate_game_directory};

const INITIAL_CONFIGURATION: &str = "version: 1\ninstallations: []\nselected_installation: null\n";
const LOCK_TIMEOUT: Duration = Duration::from_secs(10);

/// Coordinates the per-user configuration shared by ChillMelon processes.
#[derive(Debug)]
pub struct ConfigurationStore {
  directory: PathBuf,
}

/// A failure accessing or updating the configuration store.
#[derive(Debug)]
pub enum ConfigurationStoreError {
  Configuration(ConfigurationError),
  Io {
    action: &'static str,
    path: PathBuf,
    source: io::Error,
  },
  Resolution {
    action: &'static str,
    path: PathBuf,
    source: io::Error,
  },
  Lock {
    path: PathBuf,
    source: io::Error,
  },
  InvalidInstallation {
    path: PathBuf,
    source: GameDirectoryError,
  },
  Conflict {
    path: PathBuf,
    detail: String,
  },
  Edit {
    path: PathBuf,
    detail: String,
  },
  Random {
    detail: String,
  },
  HomeUnavailable,
}

impl fmt::Display for ConfigurationStoreError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Configuration(source) => source.fmt(formatter),
      Self::Lock { path, source } => {
        write!(
          formatter,
          "cannot acquire configuration lock {}: {source}",
          path.display()
        )
      }
      Self::Resolution {
        action,
        path,
        source,
      }
      | Self::Io {
        action,
        path,
        source,
      } => {
        write!(formatter, "{action} {}: {source}", path.display())
      }
      Self::InvalidInstallation { path, source } => {
        write!(
          formatter,
          "invalid installation {}: {source}",
          path.display()
        )
      }
      Self::Conflict { path, detail } => {
        write!(
          formatter,
          "configuration conflict at {}: {detail}",
          path.display()
        )
      }
      Self::Edit { path, detail } => {
        write!(
          formatter,
          "cannot safely edit configuration {}: {detail}",
          path.display()
        )
      }
      Self::Random { detail } => write!(formatter, "cannot generate installation ID: {detail}"),
      Self::HomeUnavailable => write!(formatter, "cannot determine the user's home directory"),
    }
  }
}

impl Error for ConfigurationStoreError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Configuration(source) => Some(source),
      Self::Io { source, .. } | Self::Resolution { source, .. } | Self::Lock { source, .. } => {
        Some(source)
      }
      Self::InvalidInstallation { source, .. } => Some(source),
      _ => None,
    }
  }
}

impl From<ConfigurationError> for ConfigurationStoreError {
  fn from(source: ConfigurationError) -> Self {
    Self::Configuration(source)
  }
}

fn reject_traversal(path: &Path) -> io::Result<()> {
  if path
    .components()
    .any(|part| part == std::path::Component::ParentDir)
  {
    return Err(io::Error::new(
      io::ErrorKind::InvalidInput,
      "configuration path must not contain parent traversal",
    ));
  }
  Ok(())
}

pub(crate) fn absolute_path(path: &Path) -> io::Result<PathBuf> {
  reject_traversal(path)?;
  std::path::absolute(path)
}

#[cfg(windows)]
fn cache_in_directory(actual: &Path, directory: &Path) -> bool {
  use std::path::{Component, Prefix};

  // Compare only. Keep the original paths for all storage and reparse checks.
  let mut left = actual.components();
  let mut right = directory.components();
  let same_prefix = match (left.next(), right.next()) {
    (Some(Component::Prefix(a)), Some(Component::Prefix(b))) => match (a.kind(), b.kind()) {
      (Prefix::Disk(x) | Prefix::VerbatimDisk(x), Prefix::Disk(y) | Prefix::VerbatimDisk(y)) => {
        x == y
      }
      (
        Prefix::UNC(x, a) | Prefix::VerbatimUNC(x, a),
        Prefix::UNC(y, b) | Prefix::VerbatimUNC(y, b),
      ) => x.eq_ignore_ascii_case(y) && a.eq_ignore_ascii_case(b),
      _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    },
    _ => false,
  };
  same_prefix
    && right.all(|part| {
      left
        .next()
        .is_some_and(|candidate| candidate.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
    })
}

impl ConfigurationStore {
  /// Locate the store for the current user without creating any files.
  pub fn for_current_user() -> Result<Self, ConfigurationStoreError> {
    home::home_dir()
      .map(Self::from_home)
      .ok_or(ConfigurationStoreError::HomeUnavailable)
  }

  /// Locate a store under an explicitly supplied home directory.
  pub fn from_home(home: impl AsRef<Path>) -> Self {
    Self {
      // Keep invalid input intact so the absolute-only guards reject it.
      directory: absolute_path(home.as_ref())
        .unwrap_or_else(|_| home.as_ref().to_owned())
        .join(".chillmelon"),
    }
  }

  /// Explicitly initialise an empty configuration, without replacing an existing file.
  pub fn setup(&self) -> Result<(), ConfigurationStoreError> {
    let _directory = self.prepare_directory()?;
    let _lock = self.lock(true)?;
    let path = self.config_path();
    let mut temporary = stage(&self.directory)
      .map_err(|source| io_error("cannot stage configuration in", &self.directory, source))?;
    temporary
      .write_all(INITIAL_CONFIGURATION.as_bytes())
      .and_then(|()| temporary.as_file().sync_all())
      .map_err(|source| io_error("cannot stage configuration in", &self.directory, source))?;
    temporary.persist_noclobber(&path).map_err(|error| {
      if error.error.kind() == io::ErrorKind::AlreadyExists {
        self.conflict("configuration already exists")
      } else {
        io_error("cannot create configuration", &path, error.error)
      }
    })?;
    Ok(())
  }

  pub(crate) fn prepare_directory(&self) -> Result<Vec<File>, ConfigurationStoreError> {
    let _home = guard_path(
      self
        .directory
        .parent()
        .ok_or(ConfigurationStoreError::HomeUnavailable)?,
    )
    .map_err(|source| io_error("cannot protect configuration home", &self.directory, source))?;
    create_directory(&self.directory)?;
    let guard = guard_directory(&self.directory).map_err(|source| {
      io_error(
        "cannot protect configuration directory",
        &self.directory,
        source,
      )
    })?;
    hide_directory(&self.directory)?;
    Ok(guard)
  }

  /// Load configuration while holding a shared inter-process lock.
  pub fn load(&self) -> Result<Configuration, ConfigurationStoreError> {
    let _directory = self.require_configuration()?;
    let _lock = self.lock(false)?;
    let (_, configuration) = self.read()?;
    Ok(configuration)
  }

  /// Read a snapshot without creating settings or lock files. Before the first
  /// writer creates the lock, atomic replacement still gives a complete file.
  pub fn snapshot(&self) -> Result<Configuration, ConfigurationStoreError> {
    let _directory = self.require_configuration()?;
    let path = self.directory.join("config.lock");
    let _lock = match checked_open(&path, OpenKind::ExistingLock) {
      Ok(file) => Some(
        lock_file(file, false).map_err(|source| ConfigurationStoreError::Lock { path, source })?,
      ),
      Err(error) if error.kind() == io::ErrorKind::NotFound => None,
      Err(source) => return Err(ConfigurationStoreError::Lock { path, source }),
    };
    self.read().map(|(_, config)| config)
  }

  /// Resolve the shared cache from a previously read settings snapshot.
  pub fn catalogue_directory(&self, config: Option<&Configuration>) -> PathBuf {
    config
      .and_then(Configuration::catalogue_cache_directory)
      .map(Path::to_owned)
      .unwrap_or_else(|| self.directory.join("cache/catalogue"))
  }

  /// Protect the Windows application directory before refreshing a cache in its tree.
  /// Keep the returned handles alive until the refresh finishes.
  pub fn prepare_catalogue_directory(
    &self,
    directory: &Path,
  ) -> Result<Vec<File>, ConfigurationStoreError> {
    #[cfg(windows)]
    {
      let actual = std::path::absolute(directory)
        .map_err(|source| io_error("cannot resolve cache directory", directory, source))?;
      if cache_in_directory(&actual, &self.directory) {
        return self.prepare_directory();
      }
    }
    #[cfg(not(windows))]
    let _ = directory;
    Ok(Vec::new())
  }

  /// Add a user-chosen, validated game directory and return its new stable ID.
  pub fn add_installation(
    &self,
    name: &str,
    game_path: impl AsRef<Path>,
  ) -> Result<Uuid, ConfigurationStoreError> {
    let game_path = game_path.as_ref();
    let _directory = self.require_configuration()?;
    let _lock = self.lock(true)?;
    let (original, mut expected) = self.read()?;
    let name = self.valid_name(&expected, name, None)?;
    validate_game_directory(game_path).map_err(|source| {
      ConfigurationStoreError::InvalidInstallation {
        path: game_path.to_path_buf(),
        source,
      }
    })?;
    let canonical =
      fs::canonicalize(game_path).map_err(|source| ConfigurationStoreError::Resolution {
        action: "cannot resolve installation",
        path: game_path.to_owned(),
        source,
      })?;
    for existing in &expected.installations {
      let existing_path = match fs::canonicalize(existing.path()) {
        Ok(path) => path,
        Err(source) if source.kind() == io::ErrorKind::NotFound => continue,
        Err(source) => {
          return Err(ConfigurationStoreError::Resolution {
            action: "cannot resolve saved installation",
            path: existing.path().to_owned(),
            source,
          });
        }
      };
      if existing_path == canonical {
        return Err(self.conflict("installation path is already registered"));
      }
    }
    let path_text = canonical
      .to_str()
      .ok_or_else(|| self.conflict("installation path is not valid Unicode"))?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|source| ConfigurationStoreError::Random {
      detail: source.to_string(),
    })?;
    let id = uuid::Builder::from_random_bytes(random).into_uuid();
    if expected.installations.iter().any(|item| item.id() == id) {
      return Err(self.conflict("generated installation ID already exists; retry the operation"));
    }
    expected.installations.push(Installation {
      id,
      name: name.to_owned(),
      path: canonical.clone(),
    });
    self.edit(&original, &expected, |root| {
      let sequence = root.get_sequence("installations").ok_or_else(|| {
        self.edit_error("installation list cannot be edited without losing content")
      })?;
      let entry = Mapping::new_flow();
      entry.set("id", id.to_string().as_str());
      entry.set("name", name);
      entry.set("path", path_text);
      sequence.push(entry);
      Ok(())
    })?;
    Ok(id)
  }

  /// Change an installation's display name without changing its ID or path.
  pub fn rename_installation(&self, id: Uuid, name: &str) -> Result<(), ConfigurationStoreError> {
    let _directory = self.require_configuration()?;
    let _lock = self.lock(true)?;
    let (original, mut expected) = self.read()?;
    let name = self.valid_name(&expected, name, Some(id))?;
    let index = expected
      .installations
      .iter()
      .position(|item| item.id() == id)
      .ok_or_else(|| self.conflict(&format!("unknown installation ID: {id}")))?;
    expected.installations[index].name = name.to_owned();
    self.edit(&original, &expected, |root| {
      let node = root
        .get_sequence("installations")
        .and_then(|sequence| sequence.get(index))
        .ok_or_else(|| self.edit_error("installation cannot be edited without losing content"))?;
      let mapping = node
        .as_mapping()
        .ok_or_else(|| self.edit_error("installation cannot be edited without losing content"))?;
      mapping.set("name", name);
      Ok(())
    })
  }

  /// Change only the theme in the latest validated configuration.
  pub fn set_theme(&self, theme: ThemeChoice) -> Result<(), ConfigurationStoreError> {
    let _directory = self.require_configuration()?;
    let _lock = self.lock(true)?;
    let (original, mut expected) = self.read()?;
    expected.theme = theme;
    self.edit(&original, &expected, |root| {
      root.set(
        "theme",
        match theme {
          ThemeChoice::System => "system",
          ThemeChoice::Light => "light",
          ThemeChoice::Dark => "dark",
        },
      );
      Ok(())
    })
  }

  /// Select a registered installation for the GUI without changing CLI target requirements.
  pub fn select_installation(&self, id: Uuid) -> Result<(), ConfigurationStoreError> {
    self.save_selection(id, None)
  }

  /// Reject a stale GUI choice if its path changed since discovery.
  pub fn select_at_path(&self, id: Uuid, path: &Path) -> Result<(), ConfigurationStoreError> {
    self.save_selection(id, Some(path))
  }

  fn save_selection(&self, id: Uuid, path: Option<&Path>) -> Result<(), ConfigurationStoreError> {
    let _directory = self.require_configuration()?;
    let _lock = self.lock(true)?;
    let (original, mut expected) = self.read()?;
    let installation = expected
      .installations
      .iter()
      .find(|item| item.id() == id)
      .ok_or_else(|| self.conflict(&format!("unknown installation ID: {id}")))?;
    if path.is_some_and(|path| path != installation.path()) {
      return Err(self.conflict("installation path changed; scan again"));
    }
    validate_game_directory(installation.path()).map_err(|source| {
      ConfigurationStoreError::InvalidInstallation {
        path: installation.path().to_path_buf(),
        source,
      }
    })?;
    expected.selected_installation = Some(id);
    self.edit(&original, &expected, |root| {
      root.set("selected_installation", id.to_string().as_str());
      Ok(())
    })
  }

  /// Forget the GUI selection even when its game directory is unavailable.
  pub fn clear_selection(&self, displayed_id: &str) -> Result<(), ConfigurationStoreError> {
    let _directory = self.require_configuration()?;
    let _lock = self.lock(true)?;
    let (original, mut expected) = self.read()?;
    if expected
      .selected_installation
      .is_none_or(|id| id.to_string() != displayed_id)
    {
      return Err(self.conflict("saved selection changed; scan again"));
    }
    expected.selected_installation = None;
    self.edit(&original, &expected, |root| {
      root.set("selected_installation", None::<&str>);
      Ok(())
    })
  }

  fn config_path(&self) -> PathBuf {
    self.directory.join("config.yaml")
  }

  fn require_configuration(&self) -> Result<Vec<File>, ConfigurationStoreError> {
    let path = self.config_path();
    require_path(&path).map_err(Into::into)
  }

  fn lock(&self, exclusive: bool) -> Result<File, ConfigurationStoreError> {
    let path = self.directory.join("config.lock");
    acquire_lock(&self.directory, exclusive)
      .map_err(|source| ConfigurationStoreError::Lock { path, source })
  }

  fn read(&self) -> Result<(String, Configuration), ConfigurationStoreError> {
    let path = self.config_path();
    let contents = read_checked(&path).map_err(|source| read_error(&path, source))?;
    let config = parse_configuration(&path, &contents)?;
    Ok((contents, config))
  }

  fn edit(
    &self,
    original: &str,
    expected: &Configuration,
    change: impl FnOnce(&Mapping) -> Result<(), ConfigurationStoreError>,
  ) -> Result<(), ConfigurationStoreError> {
    let path = self.config_path();
    let metadata = fs::symlink_metadata(&path)
      .map_err(|source| io_error("cannot inspect configuration", &path, source))?;
    if metadata.file_type().is_symlink() {
      return Err(self.conflict("saving through a symbolic link is not supported"));
    }
    let yaml = YamlFile::from_str(original)
      .map_err(|source| self.edit_error(&format!("lossless parser: {source}")))?;
    if yaml.to_string() != original {
      return Err(self.edit_error("the YAML cannot be preserved by the lossless parser"));
    }
    let comments: Vec<String> = yaml.comments().map(|comment| comment.to_string()).collect();
    let root = yaml
      .documents()
      .next()
      .and_then(|document| document.as_mapping())
      .ok_or_else(|| self.edit_error("expected a YAML mapping"))?;
    change(&root)?;
    let edited = yaml.to_string();
    let parsed = parse_configuration(&path, &edited)?;
    if &parsed != expected {
      return Err(self.edit_error("the edit would change unexpected configuration values"));
    }
    let edited_yaml = YamlFile::from_str(&edited)
      .map_err(|source| self.edit_error(&format!("cannot verify edited YAML: {source}")))?;
    let edited_comments: Vec<String> = edited_yaml
      .comments()
      .map(|comment| comment.to_string())
      .collect();
    if comments != edited_comments {
      return Err(self.edit_error("the edit would change or remove comments"));
    }
    let mut temporary = stage(&self.directory)
      .map_err(|source| io_error("cannot stage configuration in", &self.directory, source))?;
    temporary
      .write_all(edited.as_bytes())
      .and_then(|()| temporary.as_file().sync_all())
      .map_err(|source| io_error("cannot stage configuration in", &self.directory, source))?;
    // A snapshot can open the file just before the first writer creates the lock.
    // MoveFileExW may then deny replacement until that reader closes its handle.
    let start = Instant::now();
    loop {
      let current = read_checked(&path)
        .map_err(|source| io_error("cannot recheck configuration", &path, source))?;
      if current != original {
        return Err(self.conflict("file changed while saving; retry after reviewing it"));
      }
      match temporary.persist(&path) {
        Ok(_) => return Ok(()),
        // ERROR_ACCESS_DENIED or ERROR_SHARING_VIOLATION.
        Err(error)
          if cfg!(windows)
            && matches!(error.error.raw_os_error(), Some(5 | 32))
            && start.elapsed() < Duration::from_secs(1) =>
        {
          temporary = error.file;
          thread::sleep(Duration::from_millis(20));
        }
        Err(error) => return Err(io_error("cannot replace configuration", &path, error.error)),
      }
    }
  }

  fn conflict(&self, detail: &str) -> ConfigurationStoreError {
    ConfigurationStoreError::Conflict {
      path: self.config_path(),
      detail: detail.to_owned(),
    }
  }

  fn edit_error(&self, detail: &str) -> ConfigurationStoreError {
    ConfigurationStoreError::Edit {
      path: self.config_path(),
      detail: detail.to_owned(),
    }
  }

  fn valid_name<'a>(
    &self,
    configuration: &Configuration,
    name: &'a str,
    except: Option<Uuid>,
  ) -> Result<&'a str, ConfigurationStoreError> {
    let name = name.trim();
    if name.is_empty() {
      return Err(self.conflict("installation name must not be empty"));
    }
    if configuration
      .installation_by_name(name)
      .is_some_and(|item| Some(item.id()) != except)
    {
      return Err(self.conflict(&format!("duplicate installation name: {name}")));
    }
    Ok(name)
  }
}

fn protection_error(error: crate::OperationStoreError) -> io::Error {
  match error {
    crate::OperationStoreError::Io { source, .. } => source,
    crate::OperationStoreError::InsecureStorage { path, detail } => io::Error::new(
      io::ErrorKind::PermissionDenied,
      format!(
        "unsafe configuration storage at {}: {detail}",
        path.display()
      ),
    ),
    other => io::Error::new(io::ErrorKind::PermissionDenied, other.to_string()),
  }
}

// Linux ownership and write checks keep each checked name stable. Windows
// needs every no-delete handle until the last read, cleanup or rename.
fn guard_path(path: &Path) -> io::Result<Vec<File>> {
  reject_traversal(path)?;
  #[cfg(target_os = "linux")]
  {
    crate::operation_store::check_storage_path(path).map_err(protection_error)?;
    Ok(Vec::new())
  }
  #[cfg(windows)]
  {
    crate::windows_storage_path::hold_checked_ancestors(path, |file, component| {
      crate::windows_storage_acl::check_ancestor(file, component).map_err(protection_error)
    })
  }
  #[cfg(not(any(windows, target_os = "linux")))]
  {
    Err(io::Error::new(
      io::ErrorKind::Unsupported,
      "configuration protection unavailable",
    ))
  }
}

fn guard_directory(path: &Path) -> io::Result<Vec<File>> {
  let guard = guard_path(path)?;
  #[cfg(target_os = "linux")]
  {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path)?;
    if metadata.uid() != rustix::process::geteuid().as_raw() || metadata.mode() & 0o022 != 0 {
      return Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "configuration directory must belong to you and deny writes by others",
      ));
    }
  }
  #[cfg(windows)]
  crate::windows_storage_acl::check_configuration_directory(path).map_err(protection_error)?;
  Ok(guard)
}

pub(crate) fn require_path(path: &Path) -> Result<Vec<File>, ConfigurationError> {
  let directory = path.parent().unwrap_or(Path::new("."));
  let guard = guard_directory(directory).map_err(|source| read_error(path, source))?;
  fs::symlink_metadata(path).map_err(|source| read_error(path, source))?;
  Ok(guard)
}

fn check_file(file: &File, path: &Path) -> io::Result<()> {
  #[cfg(target_os = "linux")]
  crate::operation_store::check_owned_file(
    path,
    &file.metadata()?,
    rustix::process::geteuid().as_raw(),
  )
  .map_err(protection_error)?;
  #[cfg(windows)]
  {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
      return Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "expected a regular configuration file without reparse points",
      ));
    }
    crate::windows_storage_acl::check_open_file(file, path).map_err(protection_error)?;
  }
  Ok(())
}

enum OpenKind {
  Configuration,
  ExistingLock,
  CreateLock,
}

fn checked_open(path: &Path, kind: OpenKind) -> io::Result<File> {
  let create_lock = matches!(kind, OpenKind::CreateLock);
  let mut options = OpenOptions::new();
  options.read(true).write(create_lock).create(create_lock);
  #[cfg(target_os = "linux")]
  {
    use rustix::fs::OFlags;
    use std::os::unix::fs::OpenOptionsExt;
    options
      .mode(0o600)
      .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32);
  }
  #[cfg(windows)]
  {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
      FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    // Keep lock files pinned for the full lifetime of each handle.
    if !matches!(kind, OpenKind::Configuration) {
      options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
  }
  let file = options.open(path)?;
  check_file(&file, path)?;
  Ok(file)
}

pub(crate) fn read_checked(path: &Path) -> io::Result<String> {
  let mut contents = String::new();
  checked_open(path, OpenKind::Configuration)?.read_to_string(&mut contents)?;
  Ok(contents)
}

fn stage(directory: &Path) -> io::Result<tempfile::NamedTempFile> {
  let temporary = tempfile::NamedTempFile::new_in(directory)?;
  check_file(temporary.as_file(), temporary.path())?;
  Ok(temporary)
}

pub(crate) fn acquire_lock(directory: &Path, exclusive: bool) -> io::Result<File> {
  let file = checked_open(&directory.join("config.lock"), OpenKind::CreateLock)?;
  lock_file(file, exclusive)
}

fn lock_file(file: File, exclusive: bool) -> io::Result<File> {
  let start = Instant::now();
  loop {
    let result = if exclusive {
      file.try_lock()
    } else {
      file.try_lock_shared()
    };
    match result {
      Ok(()) => return Ok(file),
      Err(TryLockError::Error(source)) => return Err(source),
      Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_TIMEOUT => {
        thread::sleep(Duration::from_millis(20));
      }
      Err(TryLockError::WouldBlock) => {
        return Err(io::Error::new(
          io::ErrorKind::TimedOut,
          "timed out waiting for the configuration lock",
        ));
      }
    }
  }
}

fn io_error(action: &'static str, path: &Path, source: io::Error) -> ConfigurationStoreError {
  ConfigurationStoreError::Io {
    action,
    path: path.to_path_buf(),
    source,
  }
}

#[cfg(windows)]
fn create_directory(path: &Path) -> Result<(), ConfigurationStoreError> {
  crate::windows_storage_acl::create_configuration_directory(path).map_err(|e| {
    io_error(
      "cannot create configuration directory",
      path,
      protection_error(e),
    )
  })
}

#[cfg(not(windows))]
fn create_directory(path: &Path) -> Result<(), ConfigurationStoreError> {
  let builder = fs::DirBuilder::new();
  #[cfg(unix)]
  let builder = {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = builder;
    builder.mode(0o700);
    builder
  };
  match builder.create(path) {
    Ok(()) => Ok(()),
    Err(source) if source.kind() == io::ErrorKind::AlreadyExists => Ok(()),
    Err(source) => Err(io_error(
      "cannot create application directory",
      path,
      source,
    )),
  }
}

#[cfg(not(windows))]
fn hide_directory(_path: &Path) -> Result<(), ConfigurationStoreError> {
  Ok(())
}

#[cfg(windows)]
fn hide_directory(path: &Path) -> Result<(), ConfigurationStoreError> {
  use std::os::windows::ffi::OsStrExt;
  use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
  };
  let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
  // The buffer is NUL-terminated and remains alive for both Windows API calls.
  let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
  if attributes == INVALID_FILE_ATTRIBUTES {
    return Err(io_error(
      "cannot inspect application directory attributes",
      path,
      io::Error::last_os_error(),
    ));
  }
  if attributes & FILE_ATTRIBUTE_HIDDEN == 0
    // The existing flags are retained while adding the hidden attribute.
    && unsafe { SetFileAttributesW(wide.as_ptr(), attributes | FILE_ATTRIBUTE_HIDDEN) } == 0
  {
    return Err(io_error(
      "cannot hide application directory",
      path,
      io::Error::last_os_error(),
    ));
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[cfg(windows)]
  #[test]
  fn cache_prefix_aliases_keep_distinct_roots_and_namespaces_apart() {
    let ordinary = Path::new(r"\\server\share\Cache");
    let verbatim = Path::new(r"\\?\UNC\SERVER\share\cache");
    assert!(cache_in_directory(ordinary, verbatim));
    assert!(cache_in_directory(verbatim, ordinary));
    assert!(cache_in_directory(&verbatim.join("custom"), ordinary));
    assert!(!cache_in_directory(ordinary, &verbatim.join("custom")));
    assert!(!cache_in_directory(
      ordinary,
      Path::new(r"\\?\UNC\server\other\cache")
    ));
    let drive = Path::new(r"C:\cache");
    for other in [
      r"\\?\D:\cache",
      r"\\.\C:\cache",
      r"\\?\C:\other\cache",
      r"\\?\Volume{abc}\cache",
    ] {
      assert!(!cache_in_directory(drive, Path::new(other)));
    }
  }

  #[cfg(windows)]
  #[test]
  fn first_writer_replaces_configuration_after_an_unlocked_snapshot_closes() {
    let home = crate::private::tempdir().unwrap();
    let store = ConfigurationStore::from_home(home.path());
    store.setup().unwrap();
    let lock_path = store.directory.join("config.lock");
    fs::remove_file(&lock_path).unwrap();
    assert_eq!(store.snapshot().unwrap().theme(), ThemeChoice::System);
    assert!(!lock_path.exists());

    // Pause the no-lock reader after opening the file, before reading its bytes.
    let mut snapshot = checked_open(&store.config_path(), OpenKind::Configuration).unwrap();
    thread::scope(|scope| {
      let writer = scope.spawn(|| store.set_theme(ThemeChoice::Dark));
      let start = Instant::now();
      while !lock_path.exists() {
        assert!(start.elapsed() < LOCK_TIMEOUT);
        thread::yield_now();
      }
      thread::sleep(Duration::from_millis(100));
      let mut old = String::new();
      snapshot.read_to_string(&mut old).unwrap();
      assert_eq!(old, INITIAL_CONFIGURATION);
      drop(snapshot);
      writer.join().unwrap().unwrap();
    });
    let _lock = checked_open(&lock_path, OpenKind::ExistingLock).unwrap();
    assert!(fs::rename(&lock_path, home.path().join("moved")).is_err());
    assert_eq!(store.snapshot().unwrap().theme(), ThemeChoice::Dark);
  }

  #[cfg(target_os = "linux")]
  #[test]
  fn refuses_same_content_replacement_with_an_extra_link() {
    let home = crate::private::tempdir().unwrap();
    let store = ConfigurationStore::from_home(home.path());
    store.setup().unwrap();
    let _directory = store.require_configuration().unwrap();
    let _lock = store.lock(true).unwrap();
    let (original, expected) = store.read().unwrap();
    let other = home.path().join("replacement");
    crate::private::write_config(&other, &original).unwrap();
    let result = store.edit(&original, &expected, |_| {
      fs::remove_file(store.config_path()).unwrap();
      fs::hard_link(&other, store.config_path()).unwrap();
      Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(other).unwrap(), original);
    assert_eq!(fs::read_dir(&store.directory).unwrap().count(), 2);
  }

  #[cfg(windows)]
  #[test]
  fn update_blocks_replacement_of_home_and_lock() {
    let parent = crate::private::tempdir().unwrap();
    let home = parent.path().join("home");
    fs::create_dir(&home).unwrap();
    let store = ConfigurationStore::from_home(&home);
    store.setup().unwrap();
    let guard = store.require_configuration().unwrap();
    let lock = store.lock(true).unwrap();
    let moved = parent.path().join("moved");
    assert!(fs::rename(&home, &moved).is_err());
    assert!(fs::rename(store.directory.join("config.lock"), &moved).is_err());
    drop(lock);
    drop(guard);
    fs::rename(home, moved).unwrap();
  }

  #[test]
  fn refuses_to_overwrite_an_external_edit_during_an_update() {
    let home = crate::private::tempdir().unwrap();
    let store = ConfigurationStore::from_home(home.path());
    store.setup().unwrap();
    let _lock = store.lock(true).unwrap();
    let (original, expected) = store.read().unwrap();
    let changed = "# external edit\nversion: 1\ninstallations: []\nselected_installation: null\n";
    let result = store.edit(&original, &expected, |_root| {
      crate::private::write_config(store.config_path(), changed).unwrap();
      Ok(())
    });
    assert!(matches!(
      result,
      Err(ConfigurationStoreError::Conflict { .. })
    ));
    assert_eq!(fs::read_to_string(store.config_path()).unwrap(), changed);
  }
}
