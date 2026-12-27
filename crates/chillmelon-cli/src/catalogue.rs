use chillmelon_core::{
  ApprovalStatus, CatalogueRefreshOutcome, CatalogueRefreshState, CatalogueSnapshot,
  FlagListRefreshState, read_catalogue_cache, refresh_catalogue,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;
use std::time::UNIX_EPOCH;

use super::{failure, success, terminal_text};

#[cfg(test)]
mod tests;

pub fn run(directory: &Path, refresh: bool, json_mode: bool) -> ExitCode {
  let path = directory.join("catalogue.json");
  let result = if refresh {
    refresh_data(refresh_catalogue(path))
  } else {
    read_catalogue_cache(&path)
      .map(|snapshot| data(snapshot, "stale", None, None, None, false))
      .map_err(|err| err.to_string())
  };
  display(std::io::stdout().lock(), result, json_mode, refresh)
}

pub fn lookup(directory: &Path, text: &str, details: bool, json_mode: bool) -> ExitCode {
  let mut snapshot = match read_catalogue_cache(&directory.join("catalogue.json")) {
    Ok(snapshot) => snapshot,
    Err(err) => return unavailable(json_mode, &err.to_string()),
  };
  let query = text.to_lowercase();
  let id = text.parse::<i64>().ok();
  let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
  let id_only = details && !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
  snapshot.mods.retain(|item| {
    if id == Some(item.id) {
      return true;
    }
    if id_only {
      return false;
    }
    item
      .name
      .iter()
      .chain(&item.aliases)
      .chain(item.versions.iter().map(|v| &v.name))
      .any(|name| {
        if details {
          name.to_lowercase() == query
        } else {
          name.to_lowercase().contains(&query)
        }
      })
  });
  if details {
    match snapshot.mods.len() {
      0 => {
        return failure(
          json_mode,
          2,
          "catalogue_not_found",
          "No cached entry matches the selector.",
        );
      }
      1 => (),
      _ => {
        return failure(
          json_mode,
          2,
          "catalogue_ambiguous",
          "Several cached entries match the selector.",
        );
      }
    }
  }
  let value = data(snapshot, "stale", None, None, None, details);
  if json_mode {
    return success(true, "", value);
  }
  super::stdout(|out| print_catalogue(out, &value, true))
}

fn unavailable(json_mode: bool, message: &str) -> ExitCode {
  failure(
    json_mode,
    1,
    "catalogue_unavailable",
    &format!("Catalogue unavailable: {message}"),
  )
}

fn display(
  writer: impl std::io::Write,
  result: Result<Value, String>,
  json_mode: bool,
  refresh: bool,
) -> ExitCode {
  let value = match result {
    Ok(value) => value,
    Err(message) => return unavailable(json_mode, &message),
  };
  let pipe = if refresh {
    super::Pipe::Required
  } else {
    super::Pipe::Quiet
  };
  super::output(writer, ExitCode::SUCCESS, pipe, |out| {
    if json_mode {
      super::render_success(out, true, "", value)
    } else {
      print_catalogue(out, &value, false)
    }
  })
}

fn refresh_data(result: CatalogueRefreshOutcome) -> Result<Value, String> {
  let (flags, flag_error) = match result.flags {
    FlagListRefreshState::Fresh(flags) => (Some(flags), None),
    FlagListRefreshState::Unavailable(err) => (None, Some(err.to_string())),
  };
  let (snapshot, state, error) = match result.catalogue {
    CatalogueRefreshState::Fresh(snapshot) => (snapshot, "fresh", None),
    CatalogueRefreshState::Stale {
      snapshot,
      refresh_error,
    } => (snapshot, "stale", Some(refresh_error.to_string())),
    CatalogueRefreshState::Unavailable {
      refresh_error,
      cache_error,
    } => {
      let mut message = refresh_error.to_string();
      if let Some(err) = cache_error {
        message.push_str(&format!("; {err}"));
      }
      if let Some(err) = flag_error {
        message.push_str(&format!("; flags unknown: {err}"));
      }
      return Err(message);
    }
  };
  Ok(data(snapshot, state, error, flags, flag_error, false))
}

fn data(
  snapshot: CatalogueSnapshot,
  state: &str,
  error: Option<String>,
  flags: Option<BTreeMap<i64, i32>>,
  flag_error: Option<String>,
  details: bool,
) -> Value {
  let mods: Vec<_> = snapshot
    .mods
    .iter()
    .map(|item| {
      let versions: Vec<_> = item
        .versions
        .iter()
        .map(|v| {
          let mut version = json!({
            "id": v.id, "name": v.name, "version": v.mod_version, "author": v.author
          });
          if details {
            version["description"] = json!(v.description);
            version["approval_status"] = match v.approval_status {
              ApprovalStatus::Good => "good",
              ApprovalStatus::Broken => "broken",
              ApprovalStatus::Retired => "retired",
              ApprovalStatus::Missing => "missing",
              ApprovalStatus::Unknown(_) => "unknown",
            }
            .into();
          }
          version
        })
        .collect();
      json!({
        "id": item.id, "name": item.name, "aliases": item.aliases, "category": item.category,
        "flag": flags.as_ref().and_then(|markers| markers.get(&item.id)), "versions": versions
      })
    })
    .collect();
  json!({
    "state": state, "refresh_error": error, "flag_error": flag_error,
    "flags": if flags.is_some() { "fresh" } else { "unknown" },
    "last_successful_refresh_unix_seconds": snapshot.last_successful_refresh.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
    "mods": mods
  })
}

fn print_catalogue(
  out: &mut dyn std::io::Write,
  data: &Value,
  show_aliases: bool,
) -> std::io::Result<()> {
  let known = data["flags"] == "fresh";
  writeln!(
    out,
    "Catalogue: {} (last refresh: {} Unix seconds). Flags: {}.",
    data["state"].as_str().unwrap_or_default(),
    data["last_successful_refresh_unix_seconds"],
    if known { "fresh" } else { "unknown" }
  )?;
  for field in ["refresh_error", "flag_error"] {
    if let Some(message) = data[field].as_str() {
      writeln!(out, "{}", terminal_text(message))?;
    }
  }
  for item in data["mods"].as_array().into_iter().flatten() {
    let flag = match item["flag"].as_i64() {
      Some(raw) => raw.to_string(),
      None if known => "absent".into(),
      None => "unknown".into(),
    };
    writeln!(
      out,
      "{}: {} [{}] flag: {flag}",
      item["id"],
      terminal_text(item["name"].as_str().unwrap_or("(unnamed)")),
      terminal_text(item["category"].as_str().unwrap_or_default())
    )?;
    if show_aliases {
      for alias in item["aliases"].as_array().into_iter().flatten() {
        writeln!(
          out,
          "  Alias: {}",
          terminal_text(alias.as_str().unwrap_or_default())
        )?;
      }
    }
    for v in item["versions"].as_array().into_iter().flatten() {
      writeln!(
        out,
        "  {} {} by {}",
        terminal_text(v["name"].as_str().unwrap_or_default()),
        terminal_text(v["version"].as_str().unwrap_or_default()),
        terminal_text(v["author"].as_str().unwrap_or_default())
      )?;
      if let Some(status) = v["approval_status"].as_str() {
        writeln!(
          out,
          "    Approval: {status}. {}",
          terminal_text(v["description"].as_str().unwrap_or_default())
        )?;
      }
    }
  }
  if show_aliases && data["mods"].as_array().is_some_and(Vec::is_empty) {
    writeln!(out, "No matches.")?;
  }
  Ok(())
}
