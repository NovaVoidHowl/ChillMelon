use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use cildec::{CodedIndex, Metadata, PeImage, Strictness, TableId, Token};

const MAX_FILE: usize = 16 * 1024 * 1024;
const MAX_STREAMS: usize = 32;
const MAX_ATTRIBUTES: u32 = 8192;
const MAX_TABLE_ROWS: u64 = 65_536;
const MAX_FIELD: usize = 16 * 1024;
const MAX_IDENTIFIER: usize = 256;
const MAX_TYPES: u32 = 4096;
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_OWNER_LOOKUPS: usize = 65_536;

/// Metadata stored in one supported assembly-level MelonLoader attribute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MelonMetadata {
  pub name: String,
  pub version: String,
  pub author: String,
}

/// A DLL could not be inspected, or uses an unsupported metadata form.
#[derive(Debug)]
pub enum MelonMetadataError {
  Io(io::Error),
  FileIo { path: PathBuf, source: io::Error },
  NotRegularFile { path: PathBuf },
  Malformed(&'static str),
  Unsupported(&'static str),
  Limit(&'static str),
}

impl fmt::Display for MelonMetadataError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Io(error) => write!(f, "cannot read assembly: {error}"),
      Self::FileIo { path, source } => write!(f, "cannot read {}: {source}", path.display()),
      Self::NotRegularFile { path } => write!(f, "not a regular file: {}", path.display()),
      Self::Malformed(reason) => write!(f, "malformed assembly: {reason}"),
      Self::Unsupported(reason) => write!(f, "unsupported assembly metadata: {reason}"),
      Self::Limit(reason) => write!(f, "assembly exceeds inspection limit: {reason}"),
    }
  }
}

impl Error for MelonMetadataError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Io(error) => Some(error),
      Self::FileIo { source, .. } => Some(source),
      _ => None,
    }
  }
}

/// Inspect an already-open regular file, using `path` for error context.
///
/// The caller is responsible for opening the handle and associating its path.
pub fn read_melon_metadata_file(path: impl AsRef<Path>, file: File) -> Result<Vec<MelonMetadata>> {
  let path = path.as_ref();
  let metadata = file
    .metadata()
    .map_err(|source| MelonMetadataError::FileIo {
      path: path.to_owned(),
      source,
    })?;
  if !metadata.is_file() {
    return Err(MelonMetadataError::NotRegularFile {
      path: path.to_owned(),
    });
  }
  read_melon_metadata(file).map_err(|error| match error {
    MelonMetadataError::Io(source) => MelonMetadataError::FileIo {
      path: path.to_owned(),
      source,
    },
    other => other,
  })
}

type Result<T> = std::result::Result<T, MelonMetadataError>;

/// Read no more than 16 MiB plus one byte from a caller-supplied reader.
///
/// The caller controls opening the file and any blocking behaviour of the reader.
pub fn read_melon_metadata(reader: impl Read) -> Result<Vec<MelonMetadata>> {
  let mut bytes = Vec::new();
  reader
    .take(MAX_FILE as u64 + 1)
    .read_to_end(&mut bytes)
    .map_err(MelonMetadataError::Io)?;
  extract_melon_metadata(&bytes)
}

/// Inspect managed PE metadata without loading or executing the assembly.
pub fn extract_melon_metadata(bytes: &[u8]) -> Result<Vec<MelonMetadata>> {
  if bytes.len() > MAX_FILE {
    return Err(MelonMetadataError::Limit("file size"));
  }
  let image = PeImage::parse_with(bytes, Strictness::Strict)
    .map_err(|_| MelonMetadataError::Malformed("PE headers"))?;
  if image.data_directory(cildec::pe::CLI_HEADER_DIRECTORY).size < 72 {
    return Err(MelonMetadataError::Malformed("truncated CLI directory"));
  }
  let cli = image
    .cli_header()
    .map_err(|_| MelonMetadataError::Malformed("CLI header"))?;
  let length = cli.metadata.size as usize;
  let available = image
    .rva_available(cli.metadata.rva)
    .ok_or(MelonMetadataError::Malformed("metadata RVA"))?;
  if length > available {
    return Err(MelonMetadataError::Malformed(
      "truncated metadata directory",
    ));
  }
  let root = image
    .rva_slice(cli.metadata.rva, length)
    .map_err(|_| MelonMetadataError::Malformed("metadata directory"))?;
  preflight_streams(root)?;
  let metadata = image
    .metadata()
    .map_err(|_| MelonMetadataError::Malformed("metadata tables or streams"))?;
  if metadata.tables().row_count(TableId::Assembly) != 1 {
    return Err(MelonMetadataError::Malformed("expected one assembly row"));
  }
  let count = metadata.tables().row_count(TableId::CustomAttribute);
  if count > MAX_ATTRIBUTES {
    return Err(MelonMetadataError::Limit("custom attribute count"));
  }
  let mut result = Vec::new();
  let mut output_size = 0usize;
  let mut owner_budget = MAX_OWNER_LOOKUPS;
  for rid in 1..=count {
    let parent = coded(
      &metadata,
      TableId::CustomAttribute,
      rid,
      0,
      CodedIndex::HasCustomAttribute,
    )?;
    if parent.table() != Some(TableId::Assembly) || parent.rid() != 1 {
      continue;
    }
    let constructor = coded(
      &metadata,
      TableId::CustomAttribute,
      rid,
      1,
      CodedIndex::CustomAttributeType,
    )?;
    let (class_table, class_rid, member) = match constructor.table() {
      Some(TableId::MethodDef) => (
        TableId::TypeDef,
        method_owner(&metadata, constructor.rid(), &mut owner_budget)?,
        None,
      ),
      Some(TableId::MemberRef) => {
        let member = constructor.rid();
        let class = coded(
          &metadata,
          TableId::MemberRef,
          member,
          0,
          CodedIndex::MemberRefParent,
        )?;
        let table = class.table().ok_or(MelonMetadataError::Malformed(
          "attribute constructor parent",
        ))?;
        if table == TableId::TypeSpec {
          continue;
        }
        if table != TableId::TypeRef && table != TableId::TypeDef {
          return Err(MelonMetadataError::Unsupported(
            "attribute constructor parent",
          ));
        }
        (table, class.rid(), Some(member))
      }
      _ => return Err(MelonMetadataError::Malformed("attribute constructor")),
    };
    let type_name = heap_name(&metadata, class_table, class_rid, 1)?;
    let namespace = heap_name(&metadata, class_table, class_rid, 2)?;
    if namespace != b"MelonLoader"
      || (type_name != b"MelonInfoAttribute" && type_name != b"MelonModInfoAttribute")
    {
      continue;
    }
    if class_table != TableId::TypeRef || member.is_none() {
      return Err(MelonMetadataError::Unsupported(
        "local Melon attribute constructor",
      ));
    }
    let scope = coded(
      &metadata,
      TableId::TypeRef,
      class_rid,
      0,
      CodedIndex::ResolutionScope,
    )?;
    if scope.table() != Some(TableId::AssemblyRef)
      || heap_name(&metadata, TableId::AssemblyRef, scope.rid(), 6)? != b"MelonLoader"
    {
      return Err(MelonMetadataError::Unsupported(
        "Melon attribute assembly reference",
      ));
    }
    let member = member.ok_or(MelonMetadataError::Unsupported(
      "local attribute constructor",
    ))?;
    if heap_name(&metadata, TableId::MemberRef, member, 1)? != b".ctor" {
      return Err(MelonMetadataError::Malformed("attribute constructor name"));
    }
    let signature = blob(&metadata, TableId::MemberRef, member, 2)?;
    validate_signature(&metadata, signature)?;
    let value = blob(&metadata, TableId::CustomAttribute, rid, 2)?;
    let decoded = decode_value(value)?;
    output_size = output_size
      .checked_add(decoded.name.len() + decoded.version.len() + decoded.author.len())
      .ok_or(MelonMetadataError::Limit("metadata output"))?;
    if output_size > MAX_OUTPUT {
      return Err(MelonMetadataError::Limit("metadata output"));
    }
    result.push(decoded);
  }
  Ok(result)
}

fn method_owner(metadata: &Metadata<'_>, method: u32, budget: &mut usize) -> Result<u32> {
  let tables = metadata.tables();
  let count = tables.row_count(TableId::TypeDef);
  if count > MAX_TYPES {
    return Err(MelonMetadataError::Limit("type count"));
  }
  if tables.row_count(TableId::MethodPtr) != 0 {
    return Err(MelonMetadataError::Unsupported("indirect method table"));
  }
  let end = tables.row_count(TableId::MethodDef) + 1;
  for rid in 1..=count {
    *budget = budget
      .checked_sub(1)
      .ok_or(MelonMetadataError::Limit("local constructor lookup work"))?;
    let start = raw(metadata, TableId::TypeDef, rid, 5)?;
    let next = if rid == count {
      end
    } else {
      raw(metadata, TableId::TypeDef, rid + 1, 5)?
    };
    if start == 0 || start > next || next > end {
      return Err(MelonMetadataError::Malformed("type method range"));
    }
    if (start..next).contains(&method) {
      return Ok(rid);
    }
  }
  Err(MelonMetadataError::Malformed(
    "method has no declaring type",
  ))
}

// Check the metadata directory before cildec sees it. In 0.1.0 duplicate-stream
// detection is quadratic, and invalid stream offsets can overflow on 32-bit.
fn preflight_streams(root: &[u8]) -> Result<()> {
  let read_u16 = |at: usize| -> Result<u16> {
    let bytes = root
      .get(at..at.saturating_add(2))
      .ok_or(MelonMetadataError::Malformed("metadata header"))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
  };
  let read_u32 = |at: usize| -> Result<u32> {
    let bytes = root
      .get(at..at.saturating_add(4))
      .ok_or(MelonMetadataError::Malformed("metadata header"))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
  };
  if read_u32(0)? != 0x424a5342 {
    return Err(MelonMetadataError::Malformed("metadata signature"));
  }
  let version_len = read_u32(12)? as usize;
  let flags = 16usize
    .checked_add(version_len)
    .ok_or(MelonMetadataError::Malformed("metadata version length"))?;
  let count = read_u16(
    flags
      .checked_add(2)
      .ok_or(MelonMetadataError::Malformed("header"))?,
  )? as usize;
  if count > MAX_STREAMS {
    return Err(MelonMetadataError::Limit("metadata stream count"));
  }
  let mut cursor = flags
    .checked_add(4)
    .ok_or(MelonMetadataError::Malformed("metadata header"))?;
  for _ in 0..count {
    let start = read_u32(cursor)? as usize;
    let size = read_u32(
      cursor
        .checked_add(4)
        .ok_or(MelonMetadataError::Malformed("header"))?,
    )? as usize;
    let end = start
      .checked_add(size)
      .ok_or(MelonMetadataError::Malformed("metadata stream range"))?;
    if end > root.len() {
      return Err(MelonMetadataError::Malformed("metadata stream range"));
    }
    cursor = cursor
      .checked_add(8)
      .ok_or(MelonMetadataError::Malformed("metadata stream header"))?;
    let rest = root
      .get(cursor..)
      .ok_or(MelonMetadataError::Malformed("metadata stream name"))?;
    let name_len = rest
      .iter()
      .take(33)
      .position(|b| *b == 0)
      .ok_or(MelonMetadataError::Malformed("metadata stream name"))?;
    if matches!(&rest[..name_len], b"#~" | b"#-") {
      preflight_tables(&root[start..end])?;
    }
    cursor = cursor
      .checked_add((name_len + 4) & !3)
      .ok_or(MelonMetadataError::Malformed("metadata stream name"))?;
    if cursor > root.len() {
      return Err(MelonMetadataError::Malformed("metadata stream name"));
    }
  }
  Ok(())
}

// cildec checks sortedness during parsing, so bound every declared table count
// before invoking it, including counts for tables unrelated to attributes.
fn preflight_tables(stream: &[u8]) -> Result<()> {
  let valid_bytes = stream
    .get(8..16)
    .ok_or(MelonMetadataError::Malformed("table stream header"))?;
  let valid = u64::from_le_bytes(
    valid_bytes
      .try_into()
      .map_err(|_| MelonMetadataError::Malformed("table stream header"))?,
  );
  let mut cursor = 24usize;
  let mut total = 0u64;
  for table in 0..64 {
    if valid & (1u64 << table) == 0 {
      continue;
    }
    let bytes = stream
      .get(cursor..cursor + 4)
      .ok_or(MelonMetadataError::Malformed("table row counts"))?;
    let count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if table == u32::from(TableId::CustomAttribute.to_u8()) && count > MAX_ATTRIBUTES {
      return Err(MelonMetadataError::Limit("custom attribute count"));
    }
    total += u64::from(count);
    if total > MAX_TABLE_ROWS {
      return Err(MelonMetadataError::Limit("total metadata table rows"));
    }
    cursor += 4;
  }
  Ok(())
}

fn raw(metadata: &Metadata<'_>, table: TableId, rid: u32, column: usize) -> Result<u32> {
  metadata
    .tables()
    .raw_column(table, rid, column)
    .map_err(|_| MelonMetadataError::Malformed("table index"))
}

fn coded(
  metadata: &Metadata<'_>,
  table: TableId,
  rid: u32,
  column: usize,
  kind: CodedIndex,
) -> Result<Token> {
  let value = raw(metadata, table, rid, column)?;
  let target_rid = value >> kind.tag_bits();
  if target_rid == 0 || target_rid > 0x00ff_ffff {
    return Err(MelonMetadataError::Malformed("coded index"));
  }
  let token = kind
    .decode(value, 0)
    .map_err(|_| MelonMetadataError::Malformed("coded index"))?;
  let target = token
    .table()
    .ok_or(MelonMetadataError::Malformed("coded index"))?;
  if target_rid > metadata.tables().row_count(target) {
    return Err(MelonMetadataError::Malformed("coded index outside table"));
  }
  Ok(token)
}

fn heap_name<'a>(
  metadata: &Metadata<'a>,
  table: TableId,
  rid: u32,
  column: usize,
) -> Result<&'a [u8]> {
  let offset = raw(metadata, table, rid, column)? as usize;
  let rest = metadata
    .strings()
    .data()
    .get(offset..)
    .ok_or(MelonMetadataError::Malformed("string index"))?;
  let end = rest
    .iter()
    .take(MAX_IDENTIFIER + 1)
    .position(|b| *b == 0)
    .ok_or({
      if rest.len() <= MAX_IDENTIFIER {
        MelonMetadataError::Malformed("unterminated metadata identifier")
      } else {
        MelonMetadataError::Limit("metadata identifier length")
      }
    })?;
  Ok(&rest[..end])
}

fn blob<'a>(metadata: &Metadata<'a>, table: TableId, rid: u32, column: usize) -> Result<&'a [u8]> {
  let index = cildec::BlobIndex(raw(metadata, table, rid, column)?);
  let value = metadata
    .blobs()
    .get(index)
    .map_err(|_| MelonMetadataError::Malformed("blob index"))?;
  if value.len() > MAX_FIELD * 5 + 32 {
    return Err(MelonMetadataError::Limit("attribute blob size"));
  }
  Ok(value)
}

fn validate_signature(metadata: &Metadata<'_>, signature: &[u8]) -> Result<()> {
  if !signature.starts_with(&[0x20, 5, 1, 0x12]) {
    return Err(MelonMetadataError::Unsupported(
      "attribute constructor signature",
    ));
  }
  let (raw_type, used) = cildec::read_compressed_u32(&signature[4..])
    .map_err(|_| MelonMetadataError::Malformed("constructor type"))?;
  if raw_type & 3 != 1 || raw_type >> 2 == 0 || raw_type >> 2 > 0x00ff_ffff {
    return Err(MelonMetadataError::Unsupported(
      "constructor System.Type reference",
    ));
  }
  let rid = raw_type >> 2;
  let scope = coded(
    metadata,
    TableId::TypeRef,
    rid,
    0,
    CodedIndex::ResolutionScope,
  )?;
  if heap_name(metadata, TableId::TypeRef, rid, 1)? != b"Type"
    || heap_name(metadata, TableId::TypeRef, rid, 2)? != b"System"
    || scope.table() != Some(TableId::AssemblyRef)
    || !matches!(
      heap_name(metadata, TableId::AssemblyRef, scope.rid(), 6)?,
      b"mscorlib" | b"System.Runtime" | b"System.Private.CoreLib" | b"netstandard"
    )
  {
    return Err(MelonMetadataError::Unsupported(
      "constructor System.Type reference",
    ));
  }
  if signature.get(4 + used..) != Some(&[0x0e, 0x0e, 0x0e, 0x0e][..]) {
    return Err(MelonMetadataError::Unsupported(
      "attribute constructor signature",
    ));
  }
  Ok(())
}

fn decode_value(mut value: &[u8]) -> Result<MelonMetadata> {
  if !value.starts_with(&[1, 0]) {
    return Err(MelonMetadataError::Malformed("attribute prologue"));
  }
  value = &value[2..];
  let type_name = ser_string(&mut value)?;
  if type_name.is_none() {
    return Err(MelonMetadataError::Unsupported("null Melon type"));
  }
  let name = ser_string(&mut value)?.ok_or(MelonMetadataError::Unsupported("null name"))?;
  let version = ser_string(&mut value)?.ok_or(MelonMetadataError::Unsupported("null version"))?;
  let author = ser_string(&mut value)?.ok_or(MelonMetadataError::Unsupported("null author"))?;
  let _download_link = ser_string(&mut value)?;
  let count = value.get(..2).ok_or(MelonMetadataError::Malformed(
    "truncated named argument count",
  ))?;
  let count = u16::from_le_bytes([count[0], count[1]]);
  value = &value[2..];
  validate_named_arguments(value, count)?;
  Ok(MelonMetadata {
    name: name.to_owned(),
    version: version.to_owned(),
    author: author.to_owned(),
  })
}

fn validate_named_arguments(mut value: &[u8], count: u16) -> Result<()> {
  if value.len() < usize::from(count) * 4 {
    return Err(MelonMetadataError::Malformed("truncated named arguments"));
  }
  if u32::from(count) > MAX_ATTRIBUTES {
    return Err(MelonMetadataError::Limit("named argument count"));
  }
  for _ in 0..count {
    let (&tag, rest) = value
      .split_first()
      .ok_or(MelonMetadataError::Malformed("named argument tag"))?;
    if !matches!(tag, 0x53 | 0x54) {
      return Err(MelonMetadataError::Malformed("named argument tag"));
    }
    let (&kind, rest) = rest
      .split_first()
      .ok_or(MelonMetadataError::Malformed("named argument type"))?;
    let size = match kind {
      0x02 | 0x04 | 0x05 => Some(1),
      0x03 | 0x06 | 0x07 => Some(2),
      0x08 | 0x09 | 0x0c => Some(4),
      0x0a | 0x0b | 0x0d => Some(8),
      0x0e | 0x50 => None,
      0x1d | 0x51 | 0x55 => {
        return Err(MelonMetadataError::Unsupported(
          "complex named attribute arguments",
        ));
      }
      _ => return Err(MelonMetadataError::Malformed("invalid named argument type")),
    };
    value = rest;
    ser_string(&mut value)?.ok_or(MelonMetadataError::Malformed("null named argument name"))?;
    if let Some(size) = size {
      value = value.get(size..).ok_or(MelonMetadataError::Malformed(
        "truncated named argument value",
      ))?;
    } else {
      ser_string(&mut value)?;
    }
  }
  if !value.is_empty() {
    return Err(MelonMetadataError::Malformed("trailing attribute data"));
  }
  if count != 0 {
    return Err(MelonMetadataError::Unsupported("named attribute arguments"));
  }
  Ok(())
}

fn ser_string<'a>(value: &mut &'a [u8]) -> Result<Option<&'a str>> {
  if value.first() == Some(&0xff) {
    *value = &value[1..];
    return Ok(None);
  }
  let (len, used) = cildec::read_compressed_u32(value)
    .map_err(|_| MelonMetadataError::Malformed("serialised string length"))?;
  let len = len as usize;
  if len > MAX_FIELD {
    return Err(MelonMetadataError::Limit("attribute string length"));
  }
  let end = used
    .checked_add(len)
    .ok_or(MelonMetadataError::Malformed("serialised string length"))?;
  let bytes = value
    .get(used..end)
    .ok_or(MelonMetadataError::Malformed("truncated serialised string"))?;
  *value = value
    .get(end..)
    .ok_or(MelonMetadataError::Malformed("serialised string"))?;
  let text = std::str::from_utf8(bytes)
    .map_err(|_| MelonMetadataError::Malformed("serialised string UTF-8"))?;
  Ok(Some(text))
}
