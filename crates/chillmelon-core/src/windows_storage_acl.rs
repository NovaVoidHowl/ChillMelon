use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_NO_TOKEN, GENERIC_ALL, GENERIC_WRITE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
  ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
  SE_FILE_OBJECT, SetSecurityInfo,
};
use windows_sys::Win32::Security::{
  ACCESS_ALLOWED_ACE, ACL, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
  GetSecurityDescriptorControl, GetSecurityDescriptorDacl, GetTokenInformation, INHERIT_ONLY_ACE,
  IsWellKnownSid, NO_PROPAGATE_INHERIT_ACE, OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION,
  PROTECTED_DACL_SECURITY_INFORMATION, PSID, SE_DACL_PROTECTED, TOKEN_QUERY, TOKEN_USER, TokenUser,
  WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
  BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT,
  FILE_DELETE_CHILD, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
  FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES,
  GetFileInformationByHandle, READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};
use windows_sys::Win32::System::Threading::{
  GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken,
};

use crate::operation_store::OperationStoreError;

struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
  fn drop(&mut self) {
    // SAFETY: this wrapper owns a pointer allocated by a Windows LocalAlloc API.
    unsafe { LocalFree(self.0) };
  }
}

struct UserSid {
  buffer: Vec<usize>,
}

impl UserSid {
  fn current() -> io::Result<Self> {
    let mut raw = null_mut();
    // SAFETY: output points to a valid handle slot; pseudo handles remain valid.
    let thread_result = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut raw) };
    if thread_result == 0 {
      let error = io::Error::last_os_error();
      if error.raw_os_error() != Some(ERROR_NO_TOKEN as i32) {
        return Err(error);
      }
      // SAFETY: output points to a valid handle slot; the process pseudo handle is valid.
      if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) } == 0 {
        return Err(io::Error::last_os_error());
      }
    }
    // SAFETY: a successful OpenThreadToken/OpenProcessToken returns an owned handle.
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut length = 0;
    // SAFETY: a zero-length query is used to obtain the required buffer size.
    unsafe {
      GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut length);
    }
    if length < std::mem::size_of::<TOKEN_USER>() as u32 {
      return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
    // SAFETY: the aligned buffer has at least length bytes and token is live.
    if unsafe {
      GetTokenInformation(
        token.as_raw_handle(),
        TokenUser,
        buffer.as_mut_ptr().cast(),
        length,
        &mut length,
      )
    } == 0
    {
      return Err(io::Error::last_os_error());
    }
    Ok(Self { buffer })
  }

  fn as_ptr(&self) -> PSID {
    // SAFETY: GetTokenInformation populated this aligned allocation with TOKEN_USER.
    unsafe { (*(self.buffer.as_ptr().cast::<TOKEN_USER>())).User.Sid }
  }
}

struct Descriptor {
  allocation: LocalAllocation,
  owner: PSID,
  dacl: *mut ACL,
}

impl Descriptor {
  fn read(file: &File) -> io::Result<Self> {
    let mut owner = null_mut();
    let mut dacl = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: the file handle is live and all output pointers are valid.
    let result = unsafe {
      GetSecurityInfo(
        file.as_raw_handle(),
        SE_FILE_OBJECT,
        OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
        &mut owner,
        null_mut(),
        &mut dacl,
        null_mut(),
        &mut descriptor,
      )
    };
    if result != 0 {
      return Err(io::Error::from_raw_os_error(result as i32));
    }
    Ok(Self {
      allocation: LocalAllocation(descriptor),
      owner,
      dacl,
    })
  }
}

fn trusted_sid(sid: PSID, user: &UserSid) -> bool {
  // SAFETY: SIDs are supplied by Windows from a live token or security descriptor.
  unsafe {
    EqualSid(sid, user.as_ptr()) != 0
      || IsWellKnownSid(sid, WinLocalSystemSid) != 0
      || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
  }
}

fn verify_owner(
  descriptor: &Descriptor,
  user: &UserSid,
  path: &Path,
) -> Result<(), OperationStoreError> {
  if descriptor.owner.is_null() || !trusted_sid(descriptor.owner, user) {
    return Err(insecure(
      path,
      "owner is not the current user, SYSTEM or Administrators",
    ));
  }
  Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
  Ancestor,
  Directory,
  ConfigurationParent,
  File,
}

pub(crate) fn check_ancestor(file: &File, path: &Path) -> Result<(), OperationStoreError> {
  verify_acl(file, path, Scope::Ancestor)
}

fn verify_acl(file: &File, path: &Path, scope: Scope) -> Result<(), OperationStoreError> {
  let user = UserSid::current().map_err(|error| io_error(path, error))?;
  let descriptor = Descriptor::read(file).map_err(|error| io_error(path, error))?;
  let ancestor = scope == Scope::Ancestor;
  let directory = matches!(scope, Scope::Directory | Scope::ConfigurationParent);
  // Windows Modules Installer can own system directories on the profile path.
  const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
  if !(ancestor
    && !descriptor.owner.is_null()
    && sid_text(path, descriptor.owner)? == TRUSTED_INSTALLER)
  {
    verify_owner(&descriptor, &user, path)?;
  }
  if descriptor.dacl.is_null() {
    return Err(insecure(
      path,
      "missing or null DACL grants unrestricted access",
    ));
  }
  if scope == Scope::Directory {
    let mut control = 0;
    let mut revision = 0;
    // SAFETY: descriptor and output pointers are valid for this call.
    if unsafe { GetSecurityDescriptorControl(descriptor.allocation.0, &mut control, &mut revision) }
      == 0
    {
      return Err(io_error(path, io::Error::last_os_error()));
    }
    if control & SE_DACL_PROTECTED == 0 {
      return Err(insecure(
        path,
        "directory DACL inherits permissions from its parent",
      ));
    }
  }
  let mut user_full_access = false;
  // SAFETY: GetSecurityInfo returned a valid ACL in the live descriptor.
  let count = unsafe { (*descriptor.dacl).AceCount };
  for index in 0..u32::from(count) {
    let mut ace = null_mut();
    // SAFETY: the ACL is live and ace is a valid output slot.
    if unsafe { GetAce(descriptor.dacl, index, &mut ace) } == 0 {
      return Err(io_error(path, io::Error::last_os_error()));
    }
    // SAFETY: GetAce returns a pointer to an ACE inside the live ACL.
    let header = unsafe { &*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
    let ace_size = usize::from(header.AceSize);
    if ancestor && (header.AceType == 1 || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0) {
      continue;
    }
    if header.AceType != 0 || ace_size < 16 {
      return Err(insecure(path, "unsupported access-control entry"));
    }
    // SAFETY: the header identifies a sufficiently large ACCESS_ALLOWED_ACE.
    let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
    let sid: PSID = (&allowed.SidStart as *const u32).cast_mut().cast();
    // SAFETY: an allow ACE of at least 16 bytes contains the eight-byte SID header.
    let sid_header = unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), 8) };
    if sid_header[0] != 1 || sid_header[1] > 15 || 8 + 8 + usize::from(sid_header[1]) * 4 > ace_size
    {
      return Err(insecure(path, "invalid SID in access-control entry"));
    }
    if ancestor {
      // A shared root may allow creating siblings, but never replacing a child
      // or changing this directory's security or reparse attributes.
      let replacement = DELETE
        | FILE_DELETE_CHILD
        | WRITE_DAC
        | WRITE_OWNER
        | FILE_WRITE_ATTRIBUTES
        | GENERIC_ALL
        | GENERIC_WRITE;
      if allowed.Mask & replacement != 0
        && !trusted_sid(sid, &user)
        && sid_text(path, sid)? != TRUSTED_INSTALLER
      {
        return Err(insecure(
          path,
          "untrusted ancestor replacement or permission change",
        ));
      }
      continue;
    }
    if !trusted_sid(sid, &user) {
      return Err(insecure(
        path,
        "DACL grants access to an untrusted principal",
      ));
    }
    // SAFETY: both SID pointers refer to valid live Windows SIDs.
    let is_user = unsafe { EqualSid(sid, user.as_ptr()) != 0 };
    let flags = u32::from(header.AceFlags);
    let inherits = !directory
      || flags & (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE)
        == OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
        && flags & NO_PROPAGATE_INHERIT_ACE == 0;
    if is_user
      && flags & INHERIT_ONLY_ACE == 0
      && inherits
      && allowed.Mask & FILE_ALL_ACCESS == FILE_ALL_ACCESS
    {
      user_full_access = true;
    }
  }
  if !ancestor && !user_full_access {
    return Err(insecure(
      path,
      if directory {
        "current user does not have inheritable full control"
      } else {
        "current user does not have full control"
      },
    ));
  }
  Ok(())
}

fn open(path: &Path, directory: bool, write_dac: bool) -> Result<File, OperationStoreError> {
  let mut access = READ_CONTROL | FILE_READ_ATTRIBUTES;
  if write_dac {
    access |= WRITE_DAC;
  }
  let file = OpenOptions::new()
    .access_mode(access)
    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
    .custom_flags(
      FILE_FLAG_OPEN_REPARSE_POINT
        | if directory {
          FILE_FLAG_BACKUP_SEMANTICS
        } else {
          0
        },
    )
    .open(path)
    .map_err(|error| io_error(path, error))?;
  let metadata = file.metadata().map_err(|error| io_error(path, error))?;
  if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    || if directory {
      !metadata.is_dir()
    } else {
      !metadata.is_file()
    }
  {
    return Err(insecure(
      path,
      "expected a real file or directory, not a reparse point",
    ));
  }
  Ok(file)
}

pub(crate) fn check_directory(path: &Path) -> Result<(), OperationStoreError> {
  let file = open(path, true, false)?;
  verify_acl(&file, path, Scope::Directory)
}

pub(crate) fn check_configuration_directory(path: &Path) -> Result<(), OperationStoreError> {
  if path
    .file_name()
    .is_some_and(|name| name.eq_ignore_ascii_case(".chillmelon"))
  {
    return check_directory(path);
  }
  // Standalone YAML may inherit from the fully verified ancestor chain.
  verify_acl(&open(path, true, false)?, path, Scope::ConfigurationParent)
}

pub(crate) fn check_open_file(file: &File, path: &Path) -> Result<(), OperationStoreError> {
  let mut information = BY_HANDLE_FILE_INFORMATION::default();
  // SAFETY: file is live and information is a valid output structure.
  if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) } == 0 {
    return Err(io_error(path, io::Error::last_os_error()));
  }
  if information.nNumberOfLinks != 1 {
    return Err(insecure(path, "file has additional hard links"));
  }
  verify_acl(file, path, Scope::File)
}

pub(crate) fn open_checked_file(path: &Path) -> Result<File, OperationStoreError> {
  let file = open(path, false, false)?;
  check_open_file(&file, path)?;
  Ok(file)
}

fn sid_text(path: &Path, principal: PSID) -> Result<String, OperationStoreError> {
  let mut sid_string = null_mut();
  // SAFETY: user SID is valid and sid_string is a valid output slot.
  if unsafe { ConvertSidToStringSidW(principal, &mut sid_string) } == 0 {
    return Err(io_error(path, io::Error::last_os_error()));
  }
  let sid_allocation = LocalAllocation(sid_string.cast());
  let mut length = 0;
  // SAFETY: ConvertSidToStringSidW returns a null-terminated UTF-16 string.
  unsafe {
    while *sid_string.add(length) != 0 {
      length += 1;
    }
  }
  // SAFETY: the string contains length UTF-16 units before its terminator.
  let sid = String::from_utf16(unsafe { std::slice::from_raw_parts(sid_string, length) })
    .map_err(|error| io_error(path, io::Error::new(io::ErrorKind::InvalidData, error)))?;
  drop(sid_allocation);
  Ok(sid)
}

fn directory_descriptor(
  path: &Path,
  user: &UserSid,
) -> Result<LocalAllocation, OperationStoreError> {
  let sid = sid_text(path, user.as_ptr())?;
  let sddl = format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
  let wide: Vec<u16> = std::ffi::OsStr::new(&sddl)
    .encode_wide()
    .chain([0])
    .collect();
  let mut security_descriptor = null_mut();
  // SAFETY: wide is null-terminated and the output slot is valid.
  if unsafe {
    ConvertStringSecurityDescriptorToSecurityDescriptorW(
      wide.as_ptr(),
      1,
      &mut security_descriptor,
      null_mut(),
    )
  } == 0
  {
    return Err(io_error(path, io::Error::last_os_error()));
  }
  Ok(LocalAllocation(security_descriptor))
}

pub(crate) fn create_configuration_directory(path: &Path) -> Result<(), OperationStoreError> {
  use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
  use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
  let user = UserSid::current().map_err(|error| io_error(path, error))?;
  let descriptor = directory_descriptor(path, &user)?;
  let attributes = SECURITY_ATTRIBUTES {
    nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
    lpSecurityDescriptor: descriptor.0,
    bInheritHandle: 0,
  };
  let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
  if wide.contains(&0) {
    return Err(insecure(path, "invalid directory name"));
  }
  wide.push(0);
  // SAFETY: the terminated path, attributes and descriptor live through creation.
  if unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) } == 0 {
    let error = io::Error::last_os_error();
    if error.kind() != io::ErrorKind::AlreadyExists {
      return Err(io_error(path, error));
    }
  }
  Ok(())
}

pub(crate) fn protect_directory(path: &Path) -> Result<(), OperationStoreError> {
  let file = open(path, true, true)?;
  let user = UserSid::current().map_err(|error| io_error(path, error))?;
  let old = Descriptor::read(&file).map_err(|error| io_error(path, error))?;
  verify_owner(&old, &user, path)?;
  let allocation = directory_descriptor(path, &user)?;
  let security_descriptor = allocation.0;
  let mut present = 0;
  let mut dacl = null_mut();
  let mut defaulted = 0;
  // SAFETY: the descriptor and output slots are valid.
  if unsafe {
    GetSecurityDescriptorDacl(security_descriptor, &mut present, &mut dacl, &mut defaulted)
  } == 0
  {
    return Err(io_error(path, io::Error::last_os_error()));
  }
  if present == 0 || dacl.is_null() {
    return Err(insecure(path, "refusing to install a missing or null DACL"));
  }
  // SAFETY: the handle and non-null DACL are live; no owner or SACL change is requested.
  let result = unsafe {
    SetSecurityInfo(
      file.as_raw_handle(),
      SE_FILE_OBJECT,
      DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
      null_mut(),
      null_mut(),
      dacl,
      null(),
    )
  };
  if result != 0 {
    return Err(OperationStoreError::Io {
      action: "cannot change Windows storage permissions; some permissions may have changed at",
      path: path.to_path_buf(),
      source: io::Error::from_raw_os_error(result as i32),
    });
  }
  verify_acl(&file, path, Scope::Directory)
}

fn insecure(path: &Path, detail: &str) -> OperationStoreError {
  OperationStoreError::InsecureStorage {
    path: path.to_path_buf(),
    detail: detail.to_owned(),
  }
}

fn io_error(path: &Path, source: io::Error) -> OperationStoreError {
  OperationStoreError::Io {
    action: "cannot inspect or change Windows storage permissions at",
    path: path.to_path_buf(),
    source,
  }
}
