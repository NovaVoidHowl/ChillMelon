use super::*;
use rustix::fs::{Mode, OFlags, open};
use std::os::unix::fs::MetadataExt;

pub(super) fn same_file(
  held: &fs::File,
  named: &fs::File,
  path: &Path,
) -> Result<(), OperationStoreError> {
  let identity = |file: &fs::File| {
    file
      .metadata()
      .map(|m| (m.dev(), m.ino()))
      .map_err(|e| io_error("cannot inspect witness", path, e))
  };
  if identity(held)? != identity(named)? {
    return Err(invalid(path, "witness replaced"));
  }
  Ok(())
}

pub(super) fn private_file(path: &Path) -> Result<fs::File, OperationStoreError> {
  open_private(path, OFlags::RDONLY)
}

pub(super) fn open_private(path: &Path, access: OFlags) -> Result<fs::File, OperationStoreError> {
  let file = fs::File::from(
    open(
      path,
      access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
      Mode::empty(),
    )
    .map_err(|e| io_error("cannot open private file", path, e.into()))?,
  );
  let metadata = file
    .metadata()
    .map_err(|e| io_error("cannot inspect private file", path, e))?;
  check_private_file(path, &metadata, rustix::process::geteuid().as_raw())?;
  Ok(file)
}

impl Writer {
  pub(super) fn sync_directory(&self) -> Result<(), OperationStoreError> {
    let dir = &self.directory;
    check_initialisation_directory(dir)?;
    fs::File::open(dir)
      .and_then(|f| f.sync_all())
      .map_err(|e| io_error("cannot sync storage directory", dir, e))
  }
}
