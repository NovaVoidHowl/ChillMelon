use chillmelon_core::{
  CatalogueRefreshOutcome, CatalogueRefreshState, CatalogueSnapshot, FlagListRefreshState,
  read_catalogue_cache, refresh_catalogue,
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
      .map(|snapshot| data(snapshot, "stale", None, None, None))
      .map_err(|err| err.to_string())
  };
  match result {
    Err(message) => failure(
      json_mode,
      1,
      "catalogue_unavailable",
      &format!("Catalogue unavailable: {message}"),
    ),
    Ok(value) if json_mode => success(true, "", value),
    Ok(value) => {
      print_catalogue(&value);
      ExitCode::SUCCESS
    }
  }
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
  Ok(data(snapshot, state, error, flags, flag_error))
}

fn data(
  snapshot: CatalogueSnapshot,
  state: &str,
  error: Option<String>,
  flags: Option<BTreeMap<i64, i32>>,
  flag_error: Option<String>,
) -> Value {
  let mods: Vec<_> = snapshot
    .mods
    .iter()
    .map(|item| {
      let versions: Vec<_> = item
        .versions
        .iter()
        .map(|v| {
          json!({
            "id": v.id, "name": v.name, "version": v.mod_version, "author": v.author
          })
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

fn print_catalogue(data: &Value) {
  let known = data["flags"] == "fresh";
  println!(
    "Catalogue: {} (last refresh: {} Unix seconds). Flags: {}.",
    data["state"].as_str().unwrap_or_default(),
    data["last_successful_refresh_unix_seconds"],
    if known { "fresh" } else { "unknown" }
  );
  for field in ["refresh_error", "flag_error"] {
    if let Some(message) = data[field].as_str() {
      println!("{}", terminal_text(message));
    }
  }
  for item in data["mods"].as_array().into_iter().flatten() {
    let flag = match item["flag"].as_i64() {
      Some(raw) => raw.to_string(),
      None if known => "absent".into(),
      None => "unknown".into(),
    };
    println!(
      "{}: {} [{}] flag: {flag}",
      item["id"],
      terminal_text(item["name"].as_str().unwrap_or("(unnamed)")),
      terminal_text(item["category"].as_str().unwrap_or_default())
    );
    for v in item["versions"].as_array().into_iter().flatten() {
      println!(
        "  {} {} by {}",
        terminal_text(v["name"].as_str().unwrap_or_default()),
        terminal_text(v["version"].as_str().unwrap_or_default()),
        terminal_text(v["author"].as_str().unwrap_or_default())
      );
    }
  }
}
