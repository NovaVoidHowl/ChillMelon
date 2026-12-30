use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[cfg(target_os = "linux")]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

#[cfg(not(target_os = "linux"))]
pub use tempfile::tempdir;

#[cfg(target_os = "linux")]
pub fn tempdir() -> io::Result<tempfile::TempDir> {
  tempfile::Builder::new()
    .permissions(fs::Permissions::from_mode(0o700))
    .tempdir()
}

pub fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
  let mut builder = fs::DirBuilder::new();
  #[cfg(target_os = "linux")]
  builder.mode(0o700);
  builder.recursive(true).create(path)
}

pub fn write_config(path: impl AsRef<Path>, data: impl AsRef<[u8]>) -> io::Result<()> {
  let mut options = fs::OpenOptions::new();
  #[cfg(target_os = "linux")]
  options.mode(0o600);
  options
    .write(true)
    .create(true)
    .truncate(true)
    .open(path)?
    .write_all(data.as_ref())
}
