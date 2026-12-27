use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn snapshot(root: &Path) -> BTreeMap<PathBuf, (fs::FileType, Vec<u8>)> {
  let mut entries = BTreeMap::new();
  let mut dirs = vec![root.to_path_buf()];
  while let Some(dir) = dirs.pop() {
    for entry in fs::read_dir(dir).unwrap() {
      let entry = entry.unwrap();
      let path = entry.path();
      let kind = entry.file_type().unwrap();
      let bytes = if kind.is_file() {
        fs::read(&path).unwrap()
      } else {
        Vec::new()
      };
      entries.insert(path.strip_prefix(root).unwrap().to_owned(), (kind, bytes));
      if kind.is_dir() {
        dirs.push(path);
      }
    }
  }
  entries
}
