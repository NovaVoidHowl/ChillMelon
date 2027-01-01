use super::*;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, IntoRawHandle};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{
  FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_SHARE_READ,
  FILE_SHARE_WRITE, FileIdInfo, GetFileInformationByHandleEx,
};

pub(super) fn private_file(path: &Path) -> Result<fs::File, OperationStoreError> {
  open_file(path, false)
}

pub(super) fn open_file(path: &Path, create: bool) -> Result<fs::File, OperationStoreError> {
  // FlushFileBuffers needs write access. Never allow deletion while the handle lives.
  let file = fs::OpenOptions::new()
    .read(true)
    .write(true)
    .create_new(create)
    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
    .open(path)
    .map_err(|e| io_error("cannot open private file", path, e))?;
  if let Err(error) = validate_file(&file, path) {
    let _ = close_file(file, path);
    return Err(error);
  }
  Ok(file)
}

fn validate_file(file: &fs::File, path: &Path) -> Result<(), OperationStoreError> {
  let metadata = file
    .metadata()
    .map_err(|e| io_error("cannot inspect private file", path, e))?;
  if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
    return Err(invalid(path, "expected regular file without reparse point"));
  }
  crate::windows_storage_acl::check_open_file(file, path)
}

pub(super) fn same_file(
  held: &fs::File,
  named: &fs::File,
  path: &Path,
) -> Result<(), OperationStoreError> {
  let identity = |file: &fs::File| {
    let mut id = FILE_ID_INFO::default();
    // SAFETY: the live handle and output buffer match FileIdInfo.
    if unsafe {
      GetFileInformationByHandleEx(
        file.as_raw_handle(),
        FileIdInfo,
        (&raw mut id).cast(),
        std::mem::size_of::<FILE_ID_INFO>() as u32,
      )
    } == 0
    {
      return Err(io_error(
        "cannot identify private file",
        path,
        io::Error::last_os_error(),
      ));
    }
    Ok((id.VolumeSerialNumber, id.FileId.Identifier))
  };
  if identity(held)? != identity(named)? {
    return Err(invalid(path, "private file replaced"));
  }
  Ok(())
}

pub(super) fn close_file(file: fs::File, path: &Path) -> Result<(), OperationStoreError> {
  // SAFETY: into_raw_handle transfers sole responsibility for closing this handle.
  if unsafe { CloseHandle(file.into_raw_handle()) } == 0 {
    return Err(io_error(
      "cannot close private file",
      path,
      io::Error::last_os_error(),
    ));
  }
  Ok(())
}
