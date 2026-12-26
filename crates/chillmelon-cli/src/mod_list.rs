use chillmelon_core::{InstalledModInspection, MissingLocationKind, discover_installed_mods};
use serde_json::json;
use std::path::Path;
use std::process::ExitCode;

pub fn list(path: &Path, json_mode: bool) -> ExitCode {
  let report = discover_installed_mods(path, &[]);
  let mut lines = vec![format!(
    "{} DLL(s). Catalogue identification unavailable.",
    report.files.len()
  )];
  let mut files = Vec::new();
  for file in report.files {
    let path = file.path.to_string_lossy();
    let (inspection, error) = match file.inspection {
      InstalledModInspection::Recognised(found) => {
        lines.push(format!("{path}: recognised"));
        let mut metadata = Vec::new();
        for item in found.metadata {
          lines.push(format!(
            "  {} {} by {}",
            item.name, item.version, item.author
          ));
          metadata.push(json!({"name": item.name, "version": item.version, "author": item.author}));
        }
        files.push(json!({"path": path, "inspection": "recognised", "metadata": metadata}));
        continue;
      }
      InstalledModInspection::Unreadable { error } => ("unreadable", error),
      InstalledModInspection::Malformed { error } => ("malformed", error),
      InstalledModInspection::Unsupported { error } => ("unsupported", error),
    };
    lines.push(format!("{path}: {inspection} ({error})"));
    files.push(json!({"path": path, "inspection": inspection, "error": error}));
  }

  let mut issues = Vec::new();
  for issue in report.missing_locations {
    let path = issue.path.to_string_lossy();
    let kind = match issue.kind {
      MissingLocationKind::Missing => "missing",
      MissingLocationKind::NotDirectory => "not_directory",
      MissingLocationKind::Unreadable => "unreadable",
    };
    lines.push(format!("Scan issue: {path} ({kind})"));
    issues.push(json!({"path": path, "kind": kind}));
  }

  let mut conflicts = Vec::new();
  for conflict in report.conflicts {
    let paths: Vec<_> = conflict
      .paths
      .iter()
      .map(|path| path.to_string_lossy())
      .collect();
    lines.push(format!(
      "Conflict: {} ({})",
      conflict.name,
      paths.join(", ")
    ));
    conflicts.push(json!({"name": conflict.name, "paths": paths}));
  }
  for line in &mut lines {
    *line = super::terminal_text(line);
  }
  super::success(
    json_mode,
    &lines.join("\n"),
    json!({
      "identification": "unavailable",
      "files": files,
      "issues": issues,
      "conflicts": conflicts
    }),
  )
}
