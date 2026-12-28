use super::mod_state;
use chillmelon_core::{
  ConfigurationStore, InstalledModInspection, MissingLocationKind, discover_installed_mods,
};
use serde_json::{Value, json};
use std::path::Path;
use std::process::ExitCode;

pub fn by_name(name: &str, json_mode: bool) -> ExitCode {
  let config = match ConfigurationStore::for_current_user().and_then(|store| store.load()) {
    Ok(config) => config,
    Err(error) => return super::config::report(json_mode, error),
  };
  inspect_named(&config, name, None, json_mode)
}

pub fn inspect_named(
  config: &chillmelon_core::Configuration,
  name: &str,
  cache: Option<&Path>,
  json_mode: bool,
) -> ExitCode {
  match config.installation_by_name(name) {
    Some(entry) => super::inspect(entry.path(), cache, true, json_mode),
    None => super::failure(
      json_mode,
      2,
      "installation_not_found",
      &format!("No saved installation named {name}."),
    ),
  }
}

pub fn list(path: &Path, cache: Option<&Path>, json_mode: bool) -> ExitCode {
  let report = discover_installed_mods(path, &[]);
  let mut lines = vec![format!("{} DLL(s).", report.files.len())];
  let source = cache.map(|dir| mod_state::offline(dir, &mut lines));
  let state = source
    .as_ref()
    .map(|(source, _)| chillmelon_core::mod_state(&report, source));
  let mut files = Vec::new();
  for (index, file) in report.files.iter().enumerate() {
    let path = file.path.to_string_lossy();
    let failure = |kind: &str, error: &str, lines: &mut Vec<String>| {
      lines.push(format!("{path}: {kind} ({error})"));
      json!({"path": path, "inspection": kind, "error": error})
    };
    let mut data = match &file.inspection {
      InstalledModInspection::Recognised(found) => {
        lines.push(format!("{path}: recognised"));
        let mut metadata = Vec::new();
        for item in &found.metadata {
          lines.push(format!(
            "  {} {} by {}",
            item.name, item.version, item.author
          ));
          metadata.push(json!({"name": item.name, "version": item.version, "author": item.author}));
        }
        json!({"path": path, "inspection": "recognised", "metadata": metadata})
      }
      InstalledModInspection::Unreadable { error } => failure("unreadable", error, &mut lines),
      InstalledModInspection::Malformed { error } => failure("malformed", error, &mut lines),
      InstalledModInspection::Unsupported { error } => failure("unsupported", error, &mut lines),
    };
    if let Some(state) = &state {
      lines.push(mod_state::describe(&state.files[index], &mut data));
    }
    files.push(data);
  }

  let mut issues = Vec::new();
  for issue in &report.missing_locations {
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
  for conflict in state.as_ref().map_or(&report.conflicts, |s| &s.conflicts) {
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
  let mut data = json!({"files":files,"issues":issues,"conflicts":conflicts});
  if let (Some(state), Some((_, catalogue))) = (state, &source) {
    let mut entries = Vec::new();
    for row in state.catalogue_only {
      let entry = row.entry;
      let mut item =
        json!({"id":entry.id,"name":entry.name,"ambiguous_candidate":row.ambiguous_candidate});
      let status = mod_state::status(row.status, &mut item);
      let label = if row.ambiguous_candidate {
        "Possible match"
      } else {
        "Catalogue only"
      };
      lines.push(format!(
        "{label}: #{} {} ({status})",
        entry.id,
        entry.name.as_deref().unwrap_or("(unnamed)")
      ));
      entries.push(item);
    }
    data["catalogue_only"] = Value::Array(entries);
    data["catalogue"] = catalogue.clone();
  } else {
    lines[0].push_str(" Catalogue identification unavailable.");
    data["identification"] = json!("unavailable");
  }
  for line in &mut lines {
    *line = super::terminal_text(line);
  }
  super::success(json_mode, &lines.join("\n"), data)
}
