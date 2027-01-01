use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};

use crate::{ConfigurationStore, ConfigurationStoreError};

const APPLICATION_ID: i32 = 0x4348_4d4c;
const SCHEMA_VERSION: i32 = 1;
const STORE_IDENTITY: &str = "ChillMelon operation storage";
const LOCK_TIMEOUT: Duration = Duration::from_secs(10);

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

struct GuardedConnection {
  // Fields drop in declaration order, so SQLite closes while Windows handles are held.
  connection: Connection,
  path: PathBuf,
  #[cfg(windows)]
  _path_guard: Vec<fs::File>,
  #[cfg(windows)]
  _database_guard: fs::File,
}

struct StorageLock {
  _file: fs::File,
  #[cfg(windows)]
  _path_guard: Vec<fs::File>,
}

impl StorageLock {
  fn acquire_existing(directory: &Path) -> Result<Self, OperationStoreError> {
    Self::acquire(directory, false)
  }

  fn acquire(directory: &Path, create: bool) -> Result<Self, OperationStoreError> {
    let start = Instant::now();
    loop {
      match try_storage_lock(directory, create) {
        Err(OperationStoreError::Io { source, .. })
          if source.kind() == io::ErrorKind::WouldBlock && start.elapsed() < LOCK_TIMEOUT =>
        {
          std::thread::sleep(Duration::from_millis(20));
        }
        Err(OperationStoreError::Io { source, .. })
          if source.kind() == io::ErrorKind::WouldBlock =>
        {
          return Err(io_error(
            "cannot acquire operation storage lock",
            &directory.join("operations.lock"),
            io::Error::new(
              io::ErrorKind::TimedOut,
              "timed out waiting for operation storage lock",
            ),
          ));
        }
        result => return result,
      }
    }
  }
}

struct WritableConnection {
  guarded: GuardedConnection,
  _lock: StorageLock,
}

impl WritableConnection {
  fn close(self) -> Result<(), OperationStoreError> {
    let Self { guarded, _lock } = self;
    guarded.close()
  }
}

fn try_storage_lock(directory: &Path, create: bool) -> Result<StorageLock, OperationStoreError> {
  #[cfg(target_os = "linux")]
  check_initialisation_directory(directory)?;
  #[cfg(windows)]
  let _path_guard = crate::windows_storage_path::hold_storage_ancestors(directory)
    .map_err(|source| io_error("cannot protect operation storage path", directory, source))?;
  #[cfg(windows)]
  crate::windows_storage_acl::check_directory(directory)?;
  let path = directory.join("operations.lock");
  #[cfg(target_os = "linux")]
  let file = {
    use rustix::fs::{Mode, OFlags, open};
    let mut flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    flags.set(OFlags::CREATE, create);
    let descriptor = open(&path, flags, Mode::from_bits_truncate(0o600))
      .map_err(|source| io_error("cannot open operation storage lock", &path, source.into()))?;
    let file = fs::File::from(descriptor);
    let metadata = file
      .metadata()
      .map_err(|source| io_error("cannot inspect operation storage lock", &path, source))?;
    check_private_file(&path, &metadata, rustix::process::geteuid().as_raw())?;
    file
  };
  #[cfg(windows)]
  let file = {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
      FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let file = fs::OpenOptions::new()
      .read(true)
      .write(true)
      .create(create)
      .truncate(false)
      .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
      .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
      .open(&path)
      .map_err(|source| io_error("cannot open operation storage lock", &path, source))?;
    let metadata = file
      .metadata()
      .map_err(|source| io_error("cannot inspect operation storage lock", &path, source))?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
      return Err(OperationStoreError::InsecureStorage {
        path,
        detail: "operation storage lock is not a real file".to_owned(),
      });
    }
    crate::windows_storage_acl::check_open_file(&file, &path)?;
    file
  };
  #[cfg(not(any(target_os = "linux", windows)))]
  return Err(invalid(
    directory,
    "operation storage locking is unsupported on this platform",
  ));
  #[cfg(any(target_os = "linux", windows))]
  {
    file.try_lock().map_err(|error| {
      let source = match error {
        fs::TryLockError::WouldBlock => io::Error::from(io::ErrorKind::WouldBlock),
        fs::TryLockError::Error(source) => source,
      };
      io_error("cannot acquire operation storage lock", &path, source)
    })?;
    Ok(StorageLock {
      _file: file,
      #[cfg(windows)]
      _path_guard,
    })
  }
}

impl GuardedConnection {
  fn open(path: &Path, write: bool) -> Result<Self, OperationStoreError> {
    let directory = path
      .parent()
      .ok_or_else(|| invalid(path, "missing parent directory"))?;
    let metadata = fs::symlink_metadata(path).map_err(|source| {
      if source.kind() == io::ErrorKind::NotFound {
        OperationStoreError::Missing {
          path: path.to_path_buf(),
        }
      } else {
        io_error("cannot inspect operation database", path, source)
      }
    })?;
    #[cfg(target_os = "linux")]
    {
      check_initialisation_directory(directory)?;
      check_private_file(path, &metadata, rustix::process::geteuid().as_raw())?;
      check_existing_sidecars(path)?;
    }
    #[cfg(windows)]
    let _path_guard = crate::windows_storage_path::hold_storage_ancestors(directory)
      .map_err(|source| io_error("cannot protect operation storage path", directory, source))?;
    #[cfg(windows)]
    let _database_guard = {
      crate::windows_storage_acl::check_directory(directory)?;
      let file = crate::windows_storage_acl::open_checked_file(path)?;
      check_existing_sidecars(path)?;
      file
    };
    #[cfg(not(target_os = "linux"))]
    let _ = metadata;
    refuse_existing_sidecars(path)?;
    let flags = if write {
      OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
      OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    #[cfg(target_os = "linux")]
    let flags = flags | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let connection = Connection::open_with_flags(path, flags)
      .map_err(|source| sqlite_error("cannot open operation database", path, source))?;
    if write {
      connection
        .pragma_update(None, "temp_store", "MEMORY")
        .map_err(|source| sqlite_error("cannot protect SQLite temporary data", path, source))?;
      let temp_store: i32 = connection
        .pragma_query_value(None, "temp_store", |row| row.get(0))
        .map_err(|source| sqlite_error("cannot protect SQLite temporary data", path, source))?;
      if temp_store != 2 {
        return Err(invalid(
          path,
          "SQLite temporary data is not restricted to memory",
        ));
      }
    }
    Ok(Self {
      connection,
      path: path.to_path_buf(),
      #[cfg(windows)]
      _path_guard,
      #[cfg(windows)]
      _database_guard,
    })
  }

  fn close(self) -> Result<(), OperationStoreError> {
    let Self {
      connection,
      path,
      #[cfg(windows)]
      _path_guard,
      #[cfg(windows)]
      _database_guard,
    } = self;
    connection
      .close()
      .map_err(|(_, source)| sqlite_error("cannot close operation database", &path, source))
  }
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
        "SQLite sidecar {} exists; review possible recovery data before accessing the database",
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
    let _lock = StorageLock::acquire(&directory, true)?;
    refuse_existing_sidecars(&path)?;
    let temporary = tempfile::NamedTempFile::new_in(&directory)
      .map_err(|source| io_error("cannot stage operation database in", &directory, source))?;
    let temporary_path = temporary.path();
    #[cfg(windows)]
    crate::windows_storage_acl::check_open_file(temporary.as_file(), temporary_path)?;
    let mut guarded = GuardedConnection::open(temporary_path, true)?;
    let transaction = guarded
      .connection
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
    #[cfg(any(target_os = "linux", windows))]
    check_existing_sidecars(temporary_path)?;
    transaction
      .commit()
      .map_err(|source| sqlite_error("cannot commit operation database", &path, source))?;
    guarded.close()?;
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
  ///
  /// Existing sidecars and WAL-mode databases are refused for review.
  pub fn validate(&self) -> Result<(), OperationStoreError> {
    let directory = self.absolute_home()?.join(".chillmelon");
    let path = directory.join("operations.sqlite3");
    require_database(&path)?;
    let _lock = StorageLock::acquire(&directory, true)?;
    #[cfg(any(target_os = "linux", windows))]
    check_existing_sidecars(&path)?;
    refuse_existing_sidecars(&path)?;
    check_rollback_database_header(&path)?;
    let guarded = GuardedConnection::open(&path, false)?;
    validate_database(&guarded.connection, &path)
  }

  /// Check whether an existing database can currently be opened for writing.
  ///
  /// This check releases its lock before returning, so it does not authorise a
  /// later write. Operation and recovery records are not yet implemented.
  pub fn check_writable(&self) -> Result<(), OperationStoreError> {
    let path = self.absolute_home()?.join(".chillmelon/operations.sqlite3");
    open_existing_writable(&path)?.close()
  }

  fn absolute_home(&self) -> Result<PathBuf, OperationStoreError> {
    std::path::absolute(&self.home)
      .map_err(|source| io_error("cannot resolve home directory", &self.home, source))
  }
}

fn validate_database(connection: &Connection, path: &Path) -> Result<(), OperationStoreError> {
  let application_id: i32 = connection
    .pragma_query_value(None, "application_id", |row| row.get(0))
    .map_err(|source| sqlite_error("cannot read database identity", path, source))?;
  if application_id != APPLICATION_ID {
    return Err(invalid(path, "unrecognised database identity"));
  }
  let version: i32 = connection
    .pragma_query_value(None, "user_version", |row| row.get(0))
    .map_err(|source| sqlite_error("cannot read database version", path, source))?;
  if version != SCHEMA_VERSION {
    return Err(invalid(
      path,
      &format!("unsupported database version {version}"),
    ));
  }
  let identity: String = connection
    .query_row(
      "SELECT name FROM storage_identity WHERE id = 1",
      [],
      |row| row.get(0),
    )
    .map_err(|source| sqlite_error("cannot read database schema", path, source))?;
  if identity != STORE_IDENTITY {
    return Err(invalid(path, "unrecognised schema identity"));
  }
  let integrity: String = connection
    .pragma_query_value(None, "integrity_check", |row| row.get(0))
    .map_err(|source| sqlite_error("cannot check database integrity", path, source))?;
  if integrity != "ok" {
    return Err(invalid(
      path,
      &format!("integrity check failed: {integrity}"),
    ));
  }
  Ok(())
}

fn require_database(path: &Path) -> Result<(), OperationStoreError> {
  fs::symlink_metadata(path).map(|_| ()).map_err(|source| {
    if source.kind() == io::ErrorKind::NotFound {
      OperationStoreError::Missing {
        path: path.to_path_buf(),
      }
    } else {
      io_error("cannot inspect operation database", path, source)
    }
  })
}

fn open_existing_writable(path: &Path) -> Result<WritableConnection, OperationStoreError> {
  require_database(path)?;
  let directory = path
    .parent()
    .ok_or_else(|| invalid(path, "missing parent directory"))?;
  let lock = StorageLock::acquire(directory, true)?;
  refuse_existing_sidecars(path)?;
  check_rollback_database_header(path)?;
  let checked = GuardedConnection::open(path, false)?;
  validate_database(&checked.connection, path)?;
  checked.close()?;
  refuse_existing_sidecars(path)?;
  let guarded = GuardedConnection::open(path, true)?;
  ensure_sqlite_writable(&guarded.connection, path)?;
  Ok(WritableConnection {
    guarded,
    _lock: lock,
  })
}

fn ensure_sqlite_writable(connection: &Connection, path: &Path) -> Result<(), OperationStoreError> {
  let readonly = connection
    .is_readonly(rusqlite::MAIN_DB)
    .map_err(|source| sqlite_error("cannot check database write access", path, source))?;
  if readonly {
    return Err(invalid(path, "SQLite opened the database read-only"));
  }
  Ok(())
}

fn check_rollback_database_header(path: &Path) -> Result<(), OperationStoreError> {
  #[cfg(target_os = "linux")]
  let mut file = {
    use rustix::fs::{Mode, OFlags, open};
    let metadata = fs::symlink_metadata(path)
      .map_err(|source| io_error("cannot inspect operation database", path, source))?;
    check_private_file(path, &metadata, rustix::process::geteuid().as_raw())?;
    let descriptor = open(
      path,
      OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
      Mode::empty(),
    )
    .map_err(|source| io_error("cannot read operation database header", path, source.into()))?;
    let file = fs::File::from(descriptor);
    let metadata = file
      .metadata()
      .map_err(|source| io_error("cannot inspect operation database", path, source))?;
    check_private_file(path, &metadata, rustix::process::geteuid().as_raw())?;
    file
  };
  #[cfg(windows)]
  let _database_guard = crate::windows_storage_acl::open_checked_file(path)?;
  #[cfg(windows)]
  let mut file = fs::File::open(path)
    .map_err(|source| io_error("cannot read operation database header", path, source))?;
  #[cfg(not(any(target_os = "linux", windows)))]
  return Err(invalid(
    path,
    "operation storage is unsupported on this platform",
  ));
  #[cfg(any(target_os = "linux", windows))]
  {
    let mut header = [0u8; 100];
    file
      .read_exact(&mut header)
      .map_err(|source| io_error("cannot read operation database header", path, source))?;
    if &header[..16] != b"SQLite format 3\0" {
      return Err(invalid(path, "unrecognised SQLite database header"));
    }
    if header[18] != 1 || header[19] != 1 {
      return Err(invalid(
        path,
        "only rollback-journal databases can be opened",
      ));
    }
    Ok(())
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

#[cfg(windows)]
fn check_existing_sidecars(path: &Path) -> Result<(), OperationStoreError> {
  for sidecar in sidecar_paths(path) {
    match crate::windows_storage_acl::open_checked_file(&sidecar) {
      Ok(_) => {}
      Err(OperationStoreError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {}
      Err(error) => return Err(error),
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

  check_owned_file(path, metadata, effective_uid)?;
  if metadata.mode() & 0o077 != 0 {
    return Err(insecure(path, "file is accessible to other users"));
  }
  Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn check_owned_file(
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
  if metadata.mode() & 0o022 != 0 {
    return Err(insecure(path, "file is writable by other users"));
  }
  Ok(())
}

#[cfg(target_os = "linux")]
fn check_initialisation_directory(path: &Path) -> Result<(), OperationStoreError> {
  let metadata = check_storage_path(path)?;
  check_directory_metadata(path, &metadata, rustix::process::geteuid().as_raw())
}

#[cfg(target_os = "linux")]
pub(crate) fn check_storage_path(path: &Path) -> Result<fs::Metadata, OperationStoreError> {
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
  let mut components = path.components();
  if components.next() != Some(Component::RootDir) {
    return Err(insecure(path, "storage path must be absolute"));
  }
  for component in components {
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
    check_ancestor_metadata(&current_path, &metadata, effective_uid)?;
  }
  current
    .metadata()
    .map_err(|source| io_error("cannot inspect storage directory", path, source))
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

#[cfg(all(test, any(target_os = "linux", windows)))]
mod guarded_connection_tests {
  use super::*;

  #[test]
  fn worker_holds_operation_storage_lock() {
    use std::io::{BufRead, Write};

    let Some(home) = std::env::var_os("CHILLMELON_TEST_STORAGE_LOCK_HOME") else {
      return;
    };
    let directory = PathBuf::from(home).join(".chillmelon");
    let _lock = StorageLock::acquire_existing(&directory).unwrap();
    println!("storage-lock-ready");
    std::io::stdout().flush().unwrap();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).unwrap();
  }

  #[test]
  fn writable_open_waits_for_another_process_and_holds_the_lock() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    let (home, path) = setup();
    let mut child = Command::new(std::env::current_exe().unwrap())
      .args([
        "--exact",
        "operation_store::guarded_connection_tests::worker_holds_operation_storage_lock",
        "--nocapture",
      ])
      .env("CHILLMELON_TEST_STORAGE_LOCK_HOME", home.path())
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (ready_sender, ready_receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || {
      let mut stdout = BufReader::new(stdout);
      let mut line = String::new();
      loop {
        line.clear();
        if stdout.read_line(&mut line).unwrap() == 0 {
          break;
        }
        if line.contains("storage-lock-ready") {
          ready_sender.send(()).unwrap();
          break;
        }
      }
      stdout
    });
    if ready_receiver
      .recv_timeout(Duration::from_secs(10))
      .is_err()
    {
      child.kill().unwrap();
      child.wait().unwrap();
      reader.join().unwrap();
      panic!("storage lock worker did not become ready");
    }
    let _stdout = reader.join().unwrap();
    assert!(matches!(
      try_storage_lock(path.parent().unwrap(), false),
      Err(OperationStoreError::Io { source, .. }) if source.kind() == io::ErrorKind::WouldBlock
    ));

    let (sender, receiver) = mpsc::channel();
    let child_home = home.path().to_path_buf();
    let opener = std::thread::spawn(move || {
      let result = OperationStore::from_home(child_home).check_writable();
      sender.send(result).unwrap();
    });
    assert!(matches!(
      receiver.recv_timeout(Duration::from_millis(150)),
      Err(mpsc::RecvTimeoutError::Timeout)
    ));
    writeln!(child.stdin.take().unwrap(), "release").unwrap();
    assert!(child.wait().unwrap().success());
    receiver
      .recv_timeout(Duration::from_secs(5))
      .unwrap()
      .unwrap();
    opener.join().unwrap();

    let writer = open_existing_writable(&path).unwrap();
    let directory = path.parent().unwrap();
    assert!(matches!(
      try_storage_lock(directory, false),
      Err(OperationStoreError::Io { source, .. }) if source.kind() == io::ErrorKind::WouldBlock
    ));
    writer.close().unwrap();
    drop(try_storage_lock(directory, false).unwrap());
  }

  #[test]
  fn writable_open_keeps_protection_during_a_transaction() {
    let (home, path) = setup();
    let mut writer = open_existing_writable(&path).unwrap();
    let transaction = writer.guarded.connection.transaction().unwrap();
    transaction
      .execute_batch("UPDATE storage_identity SET name = 'temporary';")
      .unwrap();
    let journal = sidecar_paths(&path).next().unwrap();
    assert!(journal.exists());
    check_existing_sidecars(&path).unwrap();
    transaction.rollback().unwrap();
    writer.close().unwrap();
    assert!(!journal.exists());
    OperationStore::from_home(home.path()).validate().unwrap();
  }

  #[test]
  fn read_only_sqlite_connection_is_not_writable() {
    let (_home, path) = setup();
    let guarded = GuardedConnection::open(&path, false).unwrap();
    assert!(ensure_sqlite_writable(&guarded.connection, &path).is_err());
  }

  fn setup() -> (tempfile::TempDir, PathBuf) {
    let home = crate::private::tempdir().unwrap();
    ConfigurationStore::from_home(home.path()).setup().unwrap();
    let store = OperationStore::from_home(home.path());
    #[cfg(windows)]
    store
      .protect_directory(ConfirmDirectoryPermissionChange)
      .unwrap();
    store.initialise(ConfirmDatabaseInitialisation).unwrap();
    let path = home.path().join(".chillmelon/operations.sqlite3");
    (home, path)
  }

  #[test]
  fn guarded_writer_checks_live_rollback_journal_and_rolls_back() {
    let (home, path) = setup();
    let mut guarded = GuardedConnection::open(&path, true).unwrap();
    let temp_store: i32 = guarded
      .connection
      .pragma_query_value(None, "temp_store", |row| row.get(0))
      .unwrap();
    assert_eq!(temp_store, 2);
    let tx = guarded.connection.transaction().unwrap();
    tx.execute_batch("UPDATE storage_identity SET name = 'temporary';")
      .unwrap();
    let journal = sidecar_paths(&path).next().unwrap();
    assert!(journal.exists());
    check_existing_sidecars(&path).unwrap();
    tx.rollback().unwrap();
    guarded.close().unwrap();
    assert!(!journal.exists());
    OperationStore::from_home(home.path()).validate().unwrap();
  }

  #[test]
  fn guarded_writer_checks_live_wal_sidecars_and_closes_cleanly() {
    let (home, path) = setup();
    let mut guarded = GuardedConnection::open(&path, true).unwrap();
    let actual: String = guarded
      .connection
      .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))
      .unwrap();
    assert_eq!(actual.to_ascii_lowercase(), "wal");
    let tx = guarded.connection.transaction().unwrap();
    tx.execute_batch("UPDATE storage_identity SET name = 'temporary';")
      .unwrap();
    for sidecar in sidecar_paths(&path).skip(1) {
      assert!(sidecar.exists(), "missing {}", sidecar.display());
    }
    check_existing_sidecars(&path).unwrap();
    tx.rollback().unwrap();
    guarded.close().unwrap();
    for sidecar in sidecar_paths(&path).skip(1) {
      assert!(!sidecar.exists(), "remaining {}", sidecar.display());
    }
    assert!(matches!(
      OperationStore::from_home(home.path()).validate(),
      Err(OperationStoreError::Invalid { .. })
    ));
  }

  #[test]
  fn guarded_writer_preserves_existing_sidecars() {
    let (_home, path) = setup();
    let before = fs::read(&path).unwrap();
    for sidecar in sidecar_paths(&path) {
      fs::write(&sidecar, b"preserve").unwrap();
      #[cfg(target_os = "linux")]
      {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&sidecar, fs::Permissions::from_mode(0o600)).unwrap();
      }
      assert!(matches!(
        GuardedConnection::open(&path, true),
        Err(OperationStoreError::SidecarPresent { path }) if path == sidecar
      ));
      assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
      assert_eq!(fs::read(&path).unwrap(), before);
      fs::remove_file(sidecar).unwrap();
    }
  }

  #[cfg(windows)]
  #[test]
  fn guarded_writer_keeps_ancestors_held_until_close() {
    let (home, path) = setup();
    let moved = home.path().join("moved");
    let directory = home.path().join(".chillmelon");
    let guarded = GuardedConnection::open(&path, true).unwrap();
    assert!(fs::rename(&directory, &moved).is_err());
    guarded.close().unwrap();
    fs::rename(&directory, &moved).unwrap();
  }

  #[cfg(windows)]
  #[test]
  fn guarded_writer_keeps_ancestors_held_until_drop() {
    let (home, path) = setup();
    let moved = home.path().join("moved");
    let directory = home.path().join(".chillmelon");
    let guarded = GuardedConnection::open(&path, true).unwrap();
    assert!(fs::rename(&directory, &moved).is_err());
    drop(guarded);
    fs::rename(&directory, &moved).unwrap();
  }

  #[cfg(windows)]
  #[test]
  fn guarded_writer_refuses_insecure_existing_sidecars_without_modification() {
    let (_home, path) = setup();
    let before = fs::read(&path).unwrap();
    for sidecar in sidecar_paths(&path) {
      fs::write(&sidecar, b"preserve").unwrap();
      let status = std::process::Command::new("icacls")
        .arg(&sidecar)
        .args(["/grant", "*S-1-1-0:R"])
        .status()
        .unwrap();
      assert!(status.success(), "icacls failed: {status}");
      assert!(matches!(
        GuardedConnection::open(&path, true),
        Err(OperationStoreError::InsecureStorage { path, .. }) if path == sidecar
      ));
      assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
      assert_eq!(fs::read(&path).unwrap(), before);
      fs::remove_file(sidecar).unwrap();
    }
  }

  #[cfg(target_os = "linux")]
  #[test]
  fn guarded_writer_refuses_insecure_existing_sidecars_without_modification() {
    use std::os::unix::fs::PermissionsExt;

    let (_home, path) = setup();
    let before = fs::read(&path).unwrap();
    for sidecar in sidecar_paths(&path) {
      fs::write(&sidecar, b"preserve").unwrap();
      fs::set_permissions(&sidecar, fs::Permissions::from_mode(0o644)).unwrap();
      assert!(matches!(
        GuardedConnection::open(&path, true),
        Err(OperationStoreError::InsecureStorage { path, .. }) if path == sidecar
      ));
      assert_eq!(fs::read(&sidecar).unwrap(), b"preserve");
      assert_eq!(fs::read(&path).unwrap(), before);
      fs::remove_file(sidecar).unwrap();
    }
  }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
  use std::os::unix::fs::MetadataExt;

  use super::*;

  #[test]
  fn directory_owned_by_another_user_is_refused() {
    let directory = crate::private::tempdir().unwrap();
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

#[cfg(any(target_os = "linux", windows))]
mod writer;
