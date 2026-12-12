use chillmelon_core::{
  MelonMetadataError, extract_melon_metadata, read_melon_metadata, read_melon_metadata_file,
};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};

// A deliberately small managed PE, generated from table and heap values in
// the tests rather than from a third-party assembly.
fn fixture(attribute: &str, version: &str, signature: &[u8], parent: u16) -> Vec<u8> {
  fixture_with_count(attribute, version, signature, parent, 1)
}

fn fixture_with_count(
  attribute: &str,
  version: &str,
  signature: &[u8],
  parent: u16,
  count: u32,
) -> Vec<u8> {
  fixture_inner(attribute, version, signature, parent, count, 0)
}

fn fixture_inner(
  attribute: &str,
  version: &str,
  signature: &[u8],
  parent: u16,
  count: u32,
  local: u8,
) -> Vec<u8> {
  fixture_with_options(
    attribute,
    version,
    signature,
    parent,
    count,
    local,
    ("System.Runtime", 10, &[0, 0]),
  )
}

fn fixture_with_options(
  attribute: &str,
  version: &str,
  signature: &[u8],
  parent: u16,
  count: u32,
  local: u8,
  options: (&str, u16, &[u8]),
) -> Vec<u8> {
  let (system_assembly, system_scope, suffix) = options;
  fn u16le(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
  }
  fn u32le(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
  }
  fn string(heap: &mut Vec<u8>, value: &str) -> u16 {
    let index = heap.len() as u16;
    heap.extend_from_slice(value.as_bytes());
    heap.push(0);
    index
  }
  fn blob(heap: &mut Vec<u8>, value: &[u8]) -> u16 {
    let index = heap.len() as u16;
    length(heap, value.len());
    heap.extend_from_slice(value);
    index
  }
  fn length(out: &mut Vec<u8>, len: usize) {
    assert!(len < 0x4000);
    if len < 128 {
      out.push(len as u8);
    } else {
      out.push(0x80 | (len >> 8) as u8);
      out.push(len as u8);
    }
  }
  fn ser_string(blob: &mut Vec<u8>, value: &str) {
    length(blob, value.len());
    blob.extend_from_slice(value.as_bytes());
  }

  let mut strings = vec![0];
  let attr = string(&mut strings, attribute);
  let local_name = if local == 4 {
    string(&mut strings, "OtherAttribute")
  } else {
    attr
  };
  let namespace = string(&mut strings, "MelonLoader");
  let system_type = string(&mut strings, "Type");
  let system = string(&mut strings, "System");
  let marker = string(&mut strings, "MarkerAttribute`1");
  let constructor = string(&mut strings, ".ctor");
  let assembly = string(&mut strings, "Fixture");
  let melonloader = string(&mut strings, "MelonLoader");
  let system_assembly = string(&mut strings, system_assembly);
  let mut blobs = vec![0];
  let sig = blob(&mut blobs, signature);
  let generic = blob(&mut blobs, &[0x15, 0x12, 13, 1, 0x08]);
  let marker_sig = blob(&mut blobs, &[0x20, 0, 1]);
  let marker_value = blob(&mut blobs, &[1, 0, 0, 0]);
  let mut value = vec![1, 0];
  for item in ["Fixture.Type", "Fixture Mod", version, "Example Author"] {
    ser_string(&mut value, item);
  }
  value.push(0xff);
  value.extend_from_slice(suffix);
  let value = blob(&mut blobs, &value);
  let mut tables = Vec::new();
  u32le(&mut tables, 0);
  tables.extend_from_slice(&[2, 0, 0, 1]);
  let valid = (1u64 << 1)
    | (1 << 10)
    | (1 << 12)
    | (1 << 32)
    | (1 << 35)
    | if local != 0 && local != 5 {
      (1 << 2) | (1 << 6)
    } else {
      0
    }
    | if local == 5 { 1 << 27 } else { 0 };
  tables.extend_from_slice(&valid.to_le_bytes());
  tables.extend_from_slice(&0u64.to_le_bytes());
  for row_count in [
    Some(if local == 5 { 3u32 } else { 2u32 }),
    (local != 0 && local != 5).then_some(if local == 3 { 32 } else { 1 }),
    (local != 0 && local != 5).then_some(1),
    Some(if local == 5 { 2 } else { 1 }),
    Some(count),
    (local == 5).then_some(1),
    Some(1),
    Some(2),
  ]
  .into_iter()
  .flatten()
  {
    u32le(&mut tables, row_count);
  }
  // Two TypeRefs: MelonLoader attribute and System.Type.
  for (scope, name, ns) in [(6u16, attr, namespace), (system_scope, system_type, system)] {
    u16le(&mut tables, scope);
    u16le(&mut tables, name);
    u16le(&mut tables, ns);
  }
  if local == 5 {
    for field in [6, marker, namespace] {
      u16le(&mut tables, field);
    }
  }
  if local != 0 && local != 5 {
    for _ in 0..if local == 3 { 32 } else { 1 } {
      u32le(&mut tables, 0);
      for field in [local_name, namespace, 0, 1, 1] {
        u16le(&mut tables, field);
      }
    }
    u32le(&mut tables, 0);
    for field in [0u16, 0, constructor, sig, 1] {
      u16le(&mut tables, field);
    }
  }
  // MemberRef parent = first TypeRef.
  for field in [if local == 2 { 8 } else { 9 }, constructor, sig] {
    u16le(&mut tables, field);
  }
  if local == 5 {
    for field in [12, constructor, marker_sig] {
      u16le(&mut tables, field);
    }
  }
  // CustomAttribute constructor = first MemberRef.
  for index in 0..count {
    for field in [
      parent,
      if local == 5 && index == 0 {
        19
      } else if local == 1 || local == 3 || (local == 4 && index == 0) {
        10
      } else {
        11
      },
      if local == 5 && index == 0 {
        marker_value
      } else {
        value
      },
    ] {
      u16le(&mut tables, field);
    }
  }
  if local == 5 {
    u16le(&mut tables, generic);
  }
  // Assembly row.
  u32le(&mut tables, 0x8004);
  for field in [1u16, 0, 0, 0] {
    u16le(&mut tables, field);
  }
  u32le(&mut tables, 0);
  for field in [0u16, assembly, 0] {
    u16le(&mut tables, field);
  }
  // AssemblyRef rows for the attribute and System.Type respectively.
  for name in [melonloader, system_assembly] {
    for field in [1u16, 0, 0, 0] {
      u16le(&mut tables, field);
    }
    u32le(&mut tables, 0);
    for field in [0u16, name, 0, 0] {
      u16le(&mut tables, field);
    }
  }

  let mut metadata = Vec::new();
  u32le(&mut metadata, 0x424a5342);
  u16le(&mut metadata, 1);
  u16le(&mut metadata, 1);
  u32le(&mut metadata, 0);
  u32le(&mut metadata, 12);
  metadata.extend_from_slice(b"v4.0.30319\0\0");
  u16le(&mut metadata, 0);
  u16le(&mut metadata, 3);
  let streams: [(&[u8], &[u8]); 3] = [
    (b"#~\0\0", &tables),
    (b"#Strings\0\0\0\0", &strings),
    (b"#Blob\0\0\0", &blobs),
  ];
  let mut offset = metadata.len()
    + streams
      .iter()
      .map(|(name, _)| 8 + name.len())
      .sum::<usize>();
  for (name, data) in &streams {
    u32le(&mut metadata, offset as u32);
    u32le(&mut metadata, data.len() as u32);
    metadata.extend_from_slice(name);
    offset += data.len();
  }
  for (_, data) in streams {
    metadata.extend_from_slice(data);
  }

  let mut pe = vec![0u8; 0x400 + metadata.len()];
  pe[..2].copy_from_slice(b"MZ");
  pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
  pe[0x80..0x84].copy_from_slice(b"PE\0\0");
  pe[0x84..0x86].copy_from_slice(&0x14cu16.to_le_bytes());
  pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
  pe[0x94..0x96].copy_from_slice(&224u16.to_le_bytes());
  let optional = 0x98;
  pe[optional..optional + 2].copy_from_slice(&0x10bu16.to_le_bytes());
  pe[optional + 60..optional + 64].copy_from_slice(&0x200u32.to_le_bytes());
  pe[optional + 92..optional + 96].copy_from_slice(&16u32.to_le_bytes());
  pe[optional + 208..optional + 212].copy_from_slice(&0x2000u32.to_le_bytes());
  pe[optional + 212..optional + 216].copy_from_slice(&72u32.to_le_bytes());
  let section = optional + 224;
  pe[section + 8..section + 12].copy_from_slice(&(0x200u32 + metadata.len() as u32).to_le_bytes());
  pe[section + 12..section + 16].copy_from_slice(&0x2000u32.to_le_bytes());
  pe[section + 16..section + 20].copy_from_slice(&(0x200u32 + metadata.len() as u32).to_le_bytes());
  pe[section + 20..section + 24].copy_from_slice(&0x200u32.to_le_bytes());
  pe[0x200..0x204].copy_from_slice(&72u32.to_le_bytes());
  pe[0x204..0x206].copy_from_slice(&2u16.to_le_bytes());
  pe[0x208..0x20c].copy_from_slice(&0x2200u32.to_le_bytes());
  pe[0x20c..0x210].copy_from_slice(&(metadata.len() as u32).to_le_bytes());
  pe[0x400..].copy_from_slice(&metadata);
  pe
}

// TypeRef RID 2, encoded as TypeDefOrRef, is System.Type.
const STRING_CTOR: &[u8] = &[0x20, 5, 1, 0x12, 9, 0x0e, 0x0e, 0x0e, 0x0e];

#[test]
fn returns_all_matching_attributes_and_rejects_excessive_work() {
  let bytes = fixture_with_count("MelonInfoAttribute", "x", STRING_CTOR, 46, 2);
  assert_eq!(extract_melon_metadata(&bytes).unwrap().len(), 2);
  let bytes = fixture_with_count("MelonInfoAttribute", "x", STRING_CTOR, 46, 4_899);
  assert_eq!(extract_melon_metadata(&bytes).unwrap().len(), 4_899);
  let bytes = fixture_with_count("MelonInfoAttribute", "x", STRING_CTOR, 46, 8_192);
  assert_eq!(extract_melon_metadata(&bytes).unwrap().len(), 8_192);
  let bytes = fixture_with_count("MelonInfoAttribute", "x", STRING_CTOR, 46, 10_000);
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Limit(_))
  ));
}

#[test]
fn bounds_reading_even_for_infinite_streams() {
  struct Infinite(usize);
  impl Read for Infinite {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
      self.0 += data.len();
      data.fill(0);
      Ok(data.len())
    }
  }
  let mut source = Infinite(0);
  assert!(matches!(
    read_melon_metadata(&mut source),
    Err(MelonMetadataError::Limit(_))
  ));
  assert!(source.0 <= 16 * 1024 * 1024 + 1);
}

#[test]
fn rejects_truncated_cli_metadata_and_excess_streams() {
  let mut bytes = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
  let size = u32::from_le_bytes(bytes[0x20c..0x210].try_into().unwrap());
  bytes[0x20c..0x210].copy_from_slice(&(size + 1).to_le_bytes());
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));
  let mut bytes = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
  bytes[0x41e..0x420].copy_from_slice(&0xffffu16.to_le_bytes());
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Limit(_))
  ));
}

#[test]
fn rejects_undersized_cli_directory() {
  let mut bytes = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
  assert_eq!(extract_melon_metadata(&bytes).unwrap().len(), 1);
  bytes[0x16c..0x170].copy_from_slice(&1u32.to_le_bytes());
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));
}

#[test]
fn rejects_table_row_counts_before_parsing_table_contents() {
  for (table_name, offset, count) in [(b'~', 32, 8193u32), (b'~', 24, 65_536), (b'-', 24, 65_536)] {
    let mut bytes = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
    let header = bytes.windows(4).position(|w| w == b"#~\0\0").unwrap();
    bytes[header + 1] = table_name;
    let stream =
      0x400 + u32::from_le_bytes(bytes[header - 8..header - 4].try_into().unwrap()) as usize;
    bytes[stream + offset..stream + offset + 4].copy_from_slice(&count.to_le_bytes());
    assert!(matches!(
      extract_melon_metadata(&bytes),
      Err(MelonMetadataError::Limit(_))
    ));
  }
}

#[test]
fn extracts_both_verified_simple_attributes_and_preserves_version() {
  for attribute in ["MelonInfoAttribute", "MelonModInfoAttribute"] {
    let bytes = fixture(attribute, "release candidate 2+local", STRING_CTOR, 46);
    let result = extract_melon_metadata(&bytes).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].name, "Fixture Mod");
    assert_eq!(result[0].version, "release candidate 2+local");
    assert_eq!(result[0].author, "Example Author");
  }
}

#[test]
fn decodes_multibyte_serialised_lengths_and_unicode() {
  let version = "é".repeat(90);
  let bytes = fixture("MelonInfoAttribute", &version, STRING_CTOR, 46);
  let result = extract_melon_metadata(&bytes).unwrap();
  assert_eq!(result[0].version, version);
}

#[test]
fn rejects_matching_names_from_an_unverified_assembly_reference() {
  let mut bytes = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
  let position = bytes
    .windows(b"MelonLoader\0".len())
    .rposition(|window| window == b"MelonLoader\0")
    .unwrap();
  bytes[position] = b'X';
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Unsupported(_))
  ));
}

#[test]
fn verifies_system_type_resolution_scope() {
  for assembly in [
    "mscorlib",
    "System.Runtime",
    "System.Private.CoreLib",
    "netstandard",
  ] {
    let bytes = fixture_with_options(
      "MelonInfoAttribute",
      "1",
      STRING_CTOR,
      46,
      1,
      0,
      (assembly, 10, &[0, 0]),
    );
    assert_eq!(extract_melon_metadata(&bytes).unwrap().len(), 1);
  }
  for (assembly, scope) in [
    ("Unrelated", 10),
    ("MelonLoader", 10),
    ("System.Runtime", 7),
  ] {
    let bytes = fixture_with_options(
      "MelonInfoAttribute",
      "1",
      STRING_CTOR,
      46,
      1,
      0,
      (assembly, scope, &[0, 0]),
    );
    assert!(matches!(
      extract_melon_metadata(&bytes),
      Err(MelonMetadataError::Unsupported(_))
    ));
  }
  let bytes = fixture_with_options(
    "MelonInfoAttribute",
    "1",
    STRING_CTOR,
    46,
    1,
    0,
    ("System.Runtime", 0xfffe, &[0, 0]),
  );
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));
}

#[test]
fn distinguishes_truncated_named_count_from_named_arguments() {
  for suffix in [&[][..], &[0][..], &[1][..]] {
    let bytes = fixture_with_options(
      "MelonInfoAttribute",
      "1",
      STRING_CTOR,
      46,
      1,
      0,
      ("System.Runtime", 10, suffix),
    );
    assert!(matches!(
      extract_melon_metadata(&bytes),
      Err(MelonMetadataError::Malformed(_))
    ));
  }
  let named = [1, 0, 0x53, 0x0e, 1, b'X', 1, b'Y'];
  let bytes = fixture_with_options(
    "MelonInfoAttribute",
    "1",
    STRING_CTOR,
    46,
    1,
    0,
    ("System.Runtime", 10, &named),
  );
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Unsupported(_))
  ));
  for suffix in [
    &[1, 0, 0x54, 0x08, 1, b'X', 1, 0, 0, 0][..],
    &[1, 0, 0x53, 0x0e, 1, b'X', 0xff][..],
    &[1, 0, 0x53, 0x1d, 0x0e, 1, b'X', 0, 0, 0, 0][..],
    &[2, 0, 0x53, 0x1d, 0x0e, 1, b'X', 0, 0, 0, 0][..],
    &[1, 0, 0x53, 0x55, 1, b'E', 1, b'X', 0][..],
    &[1, 0, 0x53, 0x51, 1, b'X', 0x08, 0, 0, 0, 0][..],
  ] {
    let bytes = fixture_with_options(
      "MelonInfoAttribute",
      "1",
      STRING_CTOR,
      46,
      1,
      0,
      ("System.Runtime", 10, suffix),
    );
    assert!(matches!(
      extract_melon_metadata(&bytes),
      Err(MelonMetadataError::Unsupported(_))
    ));
  }
  for suffix in [
    &[1, 0][..],
    &[1, 0, 0x53][..],
    &[1, 0, 0x53, 0x0e, 1, b'X'][..],
    &[1, 0, 0x53, 0x0e, 1, b'X', 3, b'A'][..],
    &[1, 0, 0x53, 0x08, 1, b'X', 0, 0][..],
    &[2, 0, 0x53, 0x0e, 1, b'X', 1, b'Y'][..],
    &[1, 0, 0x52, 0x0e, 1, b'X', 1, b'Y'][..],
    &[1, 0, 0x53, 0x00, 1, b'X', 1][..],
    &[1, 0, 0x53, 0x01, 1, b'X', 1][..],
    &[1, 0, 0x53, 0x0f, 1, b'X', 1][..],
    &[1, 0, 0x53, 0xff, 1, b'X', 1][..],
    &[1, 0, 0x53, 0x0e, 1, b'X', 1, b'Y', 0][..],
  ] {
    let bytes = fixture_with_options(
      "MelonInfoAttribute",
      "1",
      STRING_CTOR,
      46,
      1,
      0,
      ("System.Runtime", 10, suffix),
    );
    assert!(
      matches!(
        extract_melon_metadata(&bytes),
        Err(MelonMetadataError::Malformed(_))
      ),
      "{suffix:?}"
    );
  }
  let bytes = fixture_with_options(
    "MelonInfoAttribute",
    "1",
    STRING_CTOR,
    46,
    1,
    0,
    ("System.Runtime", 10, &[0, 0, 42]),
  );
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));
}

#[test]
fn distinguishes_unterminated_heap_string_from_identifier_limit() {
  let mut bytes = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
  let position = bytes
    .windows(b"System.Runtime\0".len())
    .position(|window| window == b"System.Runtime\0")
    .unwrap();
  bytes[position + b"System.Runtime".len()] = b'X';
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));

  let long_name = "A".repeat(257);
  let bytes = fixture(&long_name, "1", STRING_CTOR, 46);
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Limit(_))
  ));
}

#[test]
fn ignores_unrelated_and_non_assembly_attributes() {
  assert!(
    extract_melon_metadata(&fixture("OtherAttribute", "1", STRING_CTOR, 46))
      .unwrap()
      .is_empty()
  );
  assert!(
    extract_melon_metadata(&fixture("MelonInfoAttribute", "1", STRING_CTOR, 34))
      .unwrap()
      .is_empty()
  );
}

#[test]
fn reports_unsupported_and_malformed_inputs() {
  let mut unknown_signature = STRING_CTOR.to_vec();
  unknown_signature[1] = 4;
  assert!(matches!(
    extract_melon_metadata(&fixture("MelonInfoAttribute", "1", &unknown_signature, 46)),
    Err(MelonMetadataError::Unsupported(_))
  ));
  assert!(matches!(
    extract_melon_metadata(b"not a managed assembly"),
    Err(MelonMetadataError::Malformed(_))
  ));
  let mut truncated = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
  truncated.pop();
  assert!(matches!(
    extract_melon_metadata(&truncated),
    Err(MelonMetadataError::Malformed(_))
  ));
}

#[test]
fn rejects_truncated_or_null_attribute_values() {
  let mut bytes = fixture("MelonInfoAttribute", "version", STRING_CTOR, 46);
  let position = bytes
    .windows(b"Fixture Mod".len())
    .position(|window| window == b"Fixture Mod")
    .unwrap();
  bytes[position - 1] = 0xff;
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Unsupported(_))
  ));
  let mut bytes = fixture("MelonInfoAttribute", "version", STRING_CTOR, 46);
  let position = bytes
    .windows(b"Fixture Mod".len())
    .position(|window| window == b"Fixture Mod")
    .unwrap();
  bytes[position - 1] = 0x7f;
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));
}

#[test]
fn rejects_invalid_coded_reference_instead_of_truncating_it() {
  let mut bytes = fixture("MelonInfoAttribute", "1", STRING_CTOR, 46);
  let marker = [46, 0, 11, 0];
  let position = bytes
    .windows(marker.len())
    .position(|w| w == marker)
    .unwrap();
  bytes[position + 2..position + 4].copy_from_slice(&0xfffbu16.to_le_bytes());
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));
}

#[test]
fn skips_unrelated_local_attributes_but_reports_recognised_local_forms() {
  for local in [1, 2] {
    let unrelated = fixture_inner("OtherAttribute", "1", STRING_CTOR, 46, 1, local);
    assert!(extract_melon_metadata(&unrelated).unwrap().is_empty());
    let melon = fixture_inner("MelonInfoAttribute", "1", STRING_CTOR, 46, 1, local);
    assert!(matches!(
      extract_melon_metadata(&melon),
      Err(MelonMetadataError::Unsupported(_))
    ));
  }
  let mixed = fixture_inner("MelonInfoAttribute", "version", STRING_CTOR, 46, 2, 4);
  let metadata = extract_melon_metadata(&mixed).unwrap();
  assert_eq!(metadata.len(), 1);
  assert_eq!(metadata[0].version, "version");
}

#[test]
fn skips_generic_attribute_before_melon_attribute() {
  let bytes = fixture_inner("MelonInfoAttribute", "version", STRING_CTOR, 46, 2, 5);
  let metadata = extract_melon_metadata(&bytes).unwrap();
  assert_eq!(metadata.len(), 1);
  assert_eq!(metadata[0].version, "version");
}

#[test]
fn limits_total_work_resolving_local_constructors() {
  let bytes = fixture_inner("OtherAttribute", "1", STRING_CTOR, 46, 4096, 3);
  let result = extract_melon_metadata(&bytes);
  assert!(
    matches!(result, Err(MelonMetadataError::Limit(_))),
    "{result:?}"
  );
}

#[test]
fn file_read_error_includes_path_context() {
  // A directory handle is not a regular file on platforms where it can be opened.
  if let Ok(file) = File::open(".") {
    let error = read_melon_metadata_file("example-location.dll", file).unwrap_err();
    assert!(error.to_string().contains("example-location.dll"));
  }
  let directory = tempfile::tempdir().unwrap();
  let temporary = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
  let write_only = OpenOptions::new()
    .write(true)
    .open(temporary.path())
    .unwrap();
  let error = read_melon_metadata_file(temporary.path(), write_only).unwrap_err();
  assert!(matches!(error, MelonMetadataError::FileIo { .. }));
  assert!(
    error
      .to_string()
      .contains(&temporary.path().display().to_string())
  );
}

#[test]
fn malformed_prefixes_do_not_panic() {
  let bytes = fixture("MelonInfoAttribute", "version", STRING_CTOR, 46);
  for length in 0..bytes.len() {
    let _ = extract_melon_metadata(&bytes[..length]);
  }
}

#[test]
fn reads_compiler_produced_fixture() {
  let encoded = include_str!("fixtures/compiler_fixture.hex");
  let mut lines = encoded.lines();
  let mut bytes = vec![0; lines.next().unwrap().parse().unwrap()];
  for line in lines {
    let (offset, hex) = line.split_once(':').unwrap();
    let offset = usize::from_str_radix(offset, 16).unwrap();
    for (index, pair) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
      let text = std::str::from_utf8(pair).unwrap();
      bytes[offset + index] = u8::from_str_radix(text, 16).unwrap();
    }
  }
  let metadata = extract_melon_metadata(&bytes).unwrap();
  assert_eq!(metadata.len(), 1);
  assert_eq!(metadata[0].name, "Compiled Fixture");
  assert_eq!(metadata[0].version, "2026.1-beta+local");
  assert_eq!(metadata[0].author, "Fixture Author");
  let pe = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
  let optional = pe + 24;
  let directories = match u16::from_le_bytes(bytes[optional..optional + 2].try_into().unwrap()) {
    0x10b => optional + 96,
    0x20b => optional + 112,
    _ => panic!("unexpected fixture PE format"),
  };
  bytes[directories + 14 * 8 + 4..directories + 14 * 8 + 8].copy_from_slice(&1u32.to_le_bytes());
  assert!(matches!(
    extract_melon_metadata(&bytes),
    Err(MelonMetadataError::Malformed(_))
  ));
}
