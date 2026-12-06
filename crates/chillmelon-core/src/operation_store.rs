use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::{ConfigurationStore, ConfigurationStoreError};

const APPLICATION_ID: i32 = 0x4348_4d4c;
const SCHEMA_VERSION: i32 = 1;
const STORE_IDENTITY: &str = "ChillMelon operation storage";

/// Caller confirmation that the user was warned about possible lost history.
///
/// Present that warning and obtain explicit consent before constructing this value.
/// Creating a database does not resolve any interrupted operations.
pub struct ConfirmDatabaseInitialisation;

/// Confirms the user was warned that changing directory permissions may affect existing files.
#[cfg(windows)]
pub struct ConfirmDirectoryPermissionChange;

/// Initial database lifecycle only; operation and recovery records are not yet implemented.
pub struct OperationStore {
  home: PathBuf,
}

/// A failure preparing or checking the operation database.
#[derive(Debug)]
pub enum OperationStoreError {
  Missing {
    path: PathBuf,
  },
  Configuration(ConfigurationStoreError),
  Io {
    action: &'static str,
    path: PathBuf,
    source: io::Error,
  },
  Sqlite {
    action: &'static str,
    path: PathBuf,
    source: rusqlite::Error,
  },
  Invalid {
    path: PathBuf,
    detail: String,
  },
  InsecureStorage {
    path: PathBuf,
    detail: String,
  },
  SidecarPresent {
    path: PathBuf,
  },
  HomeUnavailable,
}

impl fmt::Display for OperationStoreError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Missing { path } => write!(
        formatter,
        "operation database is missing at {}; setup or recovery is required and history may be lost",
        path.display()
      ),
      Self::Configuration(source) => write!(formatter, "configuration is unavailable: {source}"),
      Self::Io {
        action,
        path,
        source,
      } => write!(formatter, "{action} {}: {source}", path.display()),
      Self::Sqlite {
        action,
        path,
        source,
      } => write!(formatter, "{action} {}: {source}", path.display()),
      Self::Invalid { path, detail } => write!(
        formatter,
        "invalid operation database {}: {detail}",
        path.display()
      ),
      Self::InsecureStorage { path, detail } => write!(
        formatter,
        "operation storage is not private at {}: {detail}",
        path.display()
      ),
      Self::SidecarPresent { path } => write!(
        formatter,
        "SQLite sidecar {} exists; review possible recovery data before creating a database",
        path.display()
      ),
      Self::HomeUnavailable => write!(formatter, "cannot determine the user's home directory"),
    }
  }
}

impl Error for OperationStoreError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Configuration(source) => Some(source),
      Self::Io { source, .. } => Some(source),
      Self::Sqlite { source, .. } => Some(source),
      Self::Missing { .. }
      | Self::Invalid { .. }
      | Self::InsecureStorage { .. }
      | Self::SidecarPresent { .. }
      | Self::HomeUnavailable => None,
    }
  }
}

impl OperationStore {
  /// Locate the current user's store without creating files.
  pub fn for_current_user() -> Result<Self, OperationStoreError> {
    home::home_dir()
      .map(Self::from_home)
      .ok_or(OperationStoreError::HomeUnavailable)
  }

  /// Locate the store under an explicitly supplied home directory.
  pub fn from_home(home: impl AsRef<Path>) -> Self {
    Self {
      home: home.as_ref().to_path_buf(),
    }
  }

  /// Restrict the existing application directory after explicit user consent.
  ///
  /// Inherited permissions on existing children may change. A failure can leave
  /// some permissions changed; callers must report it and must not retry silently.
  #[cfg(windows)]
  pub fn protect_directory(
    &self,
    _confirmation: ConfirmDirectoryPermissionChange,
  ) -> Result<(), OperationStoreError> {
    let directory = self.absolute_home()?.join(".chillmelon");
    let _guard = crate::windows_storage_path::hold_storage_ancestors(&directory)
      .map_err(|source| io_error("cannot protect operation storage path", &directory, source))?;
    crate::windows_storage_acl::protect_directory(&directory)
  }

  /// Explicitly create an empty store without overwriting a previous database.
  ///
  /// The caller must warn about possible lost history and obtain user consent.
  /// This bootstrap does not enable operations or recovery.
  pub fn initialise(
    &self,
    _confirmation: ConfirmDatabaseInitialisation,
  ) -> Result<(), OperationStoreError> {
    let home = self.absolute_home()?;
    let directory = home.join(".chillmelon");
    #[cfg(target_os = "linux")]
    check_initialisation_directory(&directory)?;
    #[cfg(windows)]
    let _path_guard = crate::windows_storage_path::hold_storage_ancestors(&directory)
      .map_err(|source| io_error("cannot protect operation storage path", &directory, source))?;
    #[cfg(windows)]
    crate::windows_storage_acl::check_directory(&directory)?;
    ConfigurationStore::from_home(&home)
      .load()
      .map_err(OperationStoreError::Configuration)?;
    let path = directory.join("operations.sqlite3");
    refuse_existing_sidecars(&path)?;
    let temporary = tempfile::NamedTempFile::new_in(&directory)
      .map_err(|source| io_error("cannot stage operation database in", &directory, source))?;
    let temporary_path = temporary.path();
    #[cfg(windows)]
    crate::windows_storage_acl::check_open_file(temporary.as_file(), temporary_path)?;
    let mut connection =
      Connection::open_with_flags(temporary_path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|source| sqlite_error("cannot initialise operation database", &path, source))?;
    let transaction = connection
      .transaction()
      .map_err(|source| sqlite_error("cannot initialise operation database", &path, source))?;
    transaction
      .pragma_update(None, "application_id", APPLICATION_ID)
      .and_then(|()| transaction.pragma_update(None, "user_version", SCHEMA_VERSION))
      .and_then(|()| {
        transaction.execute_batch(
        "CREATE TABLE storage_identity (id INTEGER PRIMARY KEY CHECK (id = 1), name TEXT NOT NULL);
         INSERT INTO storage_identity (id, name) VALUES (1, 'ChillMelon operation storage');"
      )
      })
      .map_err(|source| sqlite_error("cannot initialise operation database", &path, source))?;
    transaction
      .commit()
      .map_err(|source| sqlite_error("cannot commit operation database", &path, source))?;
    connection
      .close()
      .map_err(|(_, source)| sqlite_error("cannot close operation database", &path, source))?;
    temporary
      .as_file()
      .sync_all()
      .map_err(|source| io_error("cannot synchronise operation database", &path, source))?;
    temporary
      .persist_noclobber(&path)
      .map_err(|error| io_error("cannot create operation database", &path, error.error))?;
    Ok(())
  }

  /// Validate the database without creating or migrating it.
  pub fn validate(&self) -> Result<(), OperationStoreError> {
    let directory = self.absolute_home()?.join(".chillmelon");
    let path = directory.join("operations.sqlite3");
    let metadata = fs::symlink_metadata(&path).map_err(|source| {
      if source.kind() == io::ErrorKind::NotFound {
        OperationStoreError::Missing { path: path.clone() }
      } else {
        io_error("cannot inspect operation database", &path, source)
      }
    })?;
    #[cfg(windows)]
    let _path_guard = crate::windows_storage_path::hold_storage_ancestors(&directory)
      .map_err(|source| io_error("cannot protect operation storage path", &directory, source))?;
    #[cfg(windows)]
    let _file_guards = {
      crate::windows_storage_acl::check_directory(&directory)?;
      let mut files = vec![crate::windows_storage_acl::open_checked_file(&path)?];
      for sidecar in sidecar_paths(&path) {
        match crate::windows_storage_acl::open_checked_file(&sidecar) {
          Ok(file) => files.push(file),
          Err(OperationStoreError::Io { source, .. })
            if source.kind() == io::ErrorKind::NotFound => {}
          Err(error) => return Err(error),
        }
      }
      files
    };
    #[cfg(target_os = "linux")]
    {
      check_initialisation_directory(&directory)?;
      check_private_file(&path, &metadata, rustix::process::geteuid().as_raw())?;
      check_existing_sidecars(&path)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = metadata;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
    #[cfg(target_os = "linux")]
    let flags = flags | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let connection = Connection::open_with_flags(&path, flags)
      .map_err(|source| sqlite_error("cannot read operation database", &path, source))?;
    let application_id: i32 = connection
      .pragma_query_value(None, "application_id", |row| row.get(0))
      .map_err(|source| sqlite_error("cannot read database identity", &path, source))?;
    if application_id != APPLICATION_ID {
      return Err(invalid(&path, "unrecognised database identity"));
    }
    let version: i32 = connection
      .pragma_query_value(None, "user_version", |row| row.get(0))
      .map_err(|source| sqlite_error("cannot read database version", &path, source))?;
    if version != SCHEMA_VERSION {
      return Err(invalid(
        &path,
        &format!("unsupported database version {version}"),
      ));
    }
    let identity: String = connection
      .query_row(
        "SELECT name FROM storage_identity WHERE id = 1",
        [],
        |row| row.get(0),
      )
      .map_err(|source| sqlite_error("cannot read database schema", &path, source))?;
    if identity != STORE_IDENTITY {
      return Err(invalid(&path, "unrecognised schema identity"));
    }
    let integrity: String = connection
      .pragma_query_value(None, "integrity_check", |row| row.get(0))
      .map_err(|source| sqlite_error("cannot check database integrity", &path, source))?;
    if integrity != "ok" {
      return Err(invalid(
        &path,
        &format!("integrity check failed: {integrity}"),
      ));
    }
    Ok(())
  }

  fn absolute_home(&self) -> Result<PathBuf, OperationStoreError> {
    std::path::absolute(&self.home)
      .map_err(|source| io_error("cannot resolve home directory", &self.home, source))
  }
}

fn sidecar_paths(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
  ["-journal", "-wal", "-shm"].into_iter().map(|suffix| {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
  })
}

fn refuse_existing_sidecars(path: &Path) -> Result<(), OperationStoreError> {
  for sidecar in sidecar_paths(path) {
    match fs::symlink_metadata(&sidecar) {
      Ok(_) => return Err(OperationStoreError::SidecarPresent { path: sidecar }),
      Err(source) if source.kind() == io::ErrorKind::NotFound => {}
      Err(source) => return Err(io_error("cannot inspect SQLite sidecar", &sidecar, source)),
    }
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn check_existing_sidecars(path: &Path) -> Result<(), OperationStoreError> {
  let effective_uid = rustix::process::geteuid().as_raw();
  for sidecar in sidecar_paths(path) {
    match fs::symlink_metadata(&sidecar) {
      Ok(metadata) => check_private_file(&sidecar, &metadata, effective_uid)?,
      Err(source) if source.kind() == io::ErrorKind::NotFound => {}
      Err(source) => return Err(io_error("cannot inspect SQLite sidecar", &sidecar, source)),
    }
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn check_private_file(
  path: &Path,
  metadata: &fs::Metadata,
  effective_uid: u32,
) -> Result<(), OperationStoreError> {
  use std::os::unix::fs::MetadataExt;

  if !metadata.file_type().is_file() || metadata.nlink() != 1 {
    return Err(insecure(
      path,
      "expected a regular file without additional links",
    ));
  }
  if metadata.uid() != effective_uid {
    return Err(insecure(path, "file is not owned by the current user"));
  }
  if metadata.mode() & 0o077 != 0 {
    return Err(insecure(path, "file is accessible to other users"));
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn check_initialisation_directory(path: &Path) -> Result<(), OperationStoreError> {
  use std::path::Component;

  use rustix::fs::{Mode, OFlags, openat};

  let effective_uid = rustix::process::geteuid().as_raw();
  let mut current = fs::File::open("/")
    .map_err(|source| io_error("cannot open filesystem root", Path::new("/"), source))?;
  let mut current_path = PathBuf::from("/");
  let root = current
    .metadata()
    .map_err(|source| io_error("cannot inspect storage ancestor", &current_path, source))?;
  check_ancestor_metadata(&current_path, &root, effective_uid)?;
  let mut components = path.components().peekable();
  if components.next() != Some(Component::RootDir) {
    return Err(insecure(path, "storage path must be absolute"));
  }
  while let Some(component) = components.next() {
    let Component::Normal(name) = component else {
      return Err(insecure(
        path,
        "storage path must not contain parent traversal",
      ));
    };
    current_path.push(name);
    let descriptor = openat(
      &current,
      name,
      OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
      Mode::empty(),
    )
    .map_err(|source| {
      io_error(
        "cannot open storage path component",
        &current_path,
        source.into(),
      )
    })?;
    current = fs::File::from(descriptor);
    let metadata = current.metadata().map_err(|source| {
      io_error(
        "cannot inspect storage path component",
        &current_path,
        source,
      )
    })?;
    if components.peek().is_none() {
      check_directory_metadata(&current_path, &metadata, effective_uid)?;
    } else {
      check_ancestor_metadata(&current_path, &metadata, effective_uid)?;
    }
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn check_ancestor_metadata(
  path: &Path,
  metadata: &fs::Metadata,
  effective_uid: u32,
) -> Result<(), OperationStoreError> {
  use std::os::unix::fs::MetadataExt;

  if !metadata.file_type().is_dir() {
    return Err(insecure(path, "storage ancestor is not a real directory"));
  }
  if metadata.uid() != effective_uid && metadata.uid() != 0 {
    return Err(insecure(path, "storage ancestor has an untrusted owner"));
  }
  let mode = metadata.mode();
  // Sticky directories protect an existing child owned by the user or root from other users.
  if mode & 0o022 != 0 && mode & 0o1000 == 0 {
    return Err(insecure(
      path,
      "storage ancestor allows other users to replace entries",
    ));
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn check_directory_metadata(
  path: &Path,
  metadata: &fs::Metadata,
  effective_uid: u32,
) -> Result<(), OperationStoreError> {
  use std::os::unix::fs::MetadataExt;

  if !metadata.file_type().is_dir() {
    return Err(insecure(
      path,
      "expected a directory, not a link or other file",
    ));
  }
  if metadata.uid() != effective_uid {
    return Err(insecure(path, "directory is not owned by the current user"));
  }
  if metadata.mode() & 0o7777 != 0o700 {
    return Err(insecure(
      path,
      "directory permissions must be 0700; review them before retrying",
    ));
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn insecure(path: &Path, detail: &str) -> OperationStoreError {
  OperationStoreError::InsecureStorage {
    path: path.to_path_buf(),
    detail: detail.to_owned(),
  }
}

fn io_error(action: &'static str, path: &Path, source: io::Error) -> OperationStoreError {
  OperationStoreError::Io {
    action,
    path: path.to_path_buf(),
    source,
  }
}

fn sqlite_error(action: &'static str, path: &Path, source: rusqlite::Error) -> OperationStoreError {
  OperationStoreError::Sqlite {
    action,
    path: path.to_path_buf(),
    source,
  }
}

fn invalid(path: &Path, detail: &str) -> OperationStoreError {
  OperationStoreError::Invalid {
    path: path.to_path_buf(),
    detail: detail.to_owned(),
  }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
  use std::os::unix::fs::MetadataExt;

  use super::*;

  #[test]
  fn directory_owned_by_another_user_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let metadata = fs::symlink_metadata(directory.path()).unwrap();
    let other_uid = metadata.uid().wrapping_add(1);
    assert!(matches!(
      check_directory_metadata(directory.path(), &metadata, other_uid),
      Err(OperationStoreError::InsecureStorage { .. })
    ));
  }

  #[test]
  fn file_owned_by_another_user_is_refused() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let metadata = file.as_file().metadata().unwrap();
    let other_uid = metadata.uid().wrapping_add(1);
    assert!(matches!(
      check_private_file(file.path(), &metadata, other_uid),
      Err(OperationStoreError::InsecureStorage { .. })
    ));
  }
}
