use chillmelon_core::{
  ApprovalStatus, CatalogueMatch, CatalogueRefreshError, CatalogueRefreshState, FileState,
  InstalledDllLocation, RemoteFetchError, VersionRelationship, read_catalogue_cache,
};
use serde_json::{Value, json};
use std::{path::Path, time::UNIX_EPOCH};

pub fn offline(directory: &Path, lines: &mut Vec<String>) -> (CatalogueRefreshState, Value) {
  // Core requires a reason for using cached data even when refresh was never attempted.
  let refresh_error = CatalogueRefreshError::Fetch(RemoteFetchError::request("offline mode"));
  match read_catalogue_cache(&directory.join("catalogue.json")) {
    Ok(snapshot) => {
      let seconds = snapshot
        .last_successful_refresh
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
      lines.push(format!(
        "Catalogue: stale (last refresh: {seconds} Unix seconds)."
      ));
      (
        CatalogueRefreshState::Stale {
          snapshot,
          refresh_error,
        },
        json!({"state":"stale","last_successful_refresh_unix_seconds":seconds}),
      )
    }
    Err(error) => {
      lines.push(format!("Catalogue unavailable: {error}"));
      let data = json!({"state":"unavailable","error":error.to_string()});
      (
        CatalogueRefreshState::Unavailable {
          refresh_error,
          cache_error: Some(error),
        },
        data,
      )
    }
  }
}

pub fn status(value: Option<ApprovalStatus>, data: &mut Value) -> String {
  let label = match value {
    Some(ApprovalStatus::Good) => "good",
    Some(ApprovalStatus::Broken) => "broken",
    Some(ApprovalStatus::Retired) => "retired",
    Some(ApprovalStatus::Missing) => "missing",
    Some(ApprovalStatus::Unknown(code)) => {
      data["status_code"] = json!(code);
      data["status"] = json!("unknown");
      return format!("unknown ({code})");
    }
    None => {
      data["status"] = Value::Null;
      return "unavailable".into();
    }
  };
  data["status"] = json!(label);
  label.into()
}

pub fn describe(row: &FileState<'_>, data: &mut Value) -> String {
  let (kind, ids): (_, &[i64]) = match &row.identification {
    Some(CatalogueMatch::Unique { .. }) => ("unique", &[]),
    Some(CatalogueMatch::Ambiguous { ids }) => ("ambiguous", ids),
    Some(CatalogueMatch::Unmatched) => ("unknown", &[]),
    None => ("unavailable", &[]),
  };
  let location = match row.file.location {
    InstalledDllLocation::Mods => "mods",
    InstalledDllLocation::ModsBroken => "mods_broken",
    InstalledDllLocation::ModsRetired => "mods_retired",
    InstalledDllLocation::Plugins => "plugins",
    InstalledDllLocation::PluginsBroken => "plugins_broken",
    InstalledDllLocation::PluginsRetired => "plugins_retired",
  };
  let relationship = match row.relationship {
    VersionRelationship::Unknown => "unknown",
    VersionRelationship::UpToDate => "up_to_date",
    VersionRelationship::InstalledNewer => "installed_newer",
    VersionRelationship::UpdateAvailable => "update_available",
  };
  data["location"] = json!(location);
  data["identification"] = json!(kind);
  data["catalogue_id"] = json!(row.entry.map(|entry| entry.id));
  data["candidate_ids"] = json!(ids);
  data["relationship"] = json!(relationship);
  let status = status(row.status, data);
  let detail = match row.entry {
    Some(entry) => format!(
      " #{} {}",
      entry.id,
      entry.name.as_deref().unwrap_or("(unnamed)")
    ),
    None if !ids.is_empty() => format!(" {ids:?}"),
    None => String::new(),
  };
  format!("  {location}: {kind}{detail}, status: {status}, version relationship: {relationship}")
}
