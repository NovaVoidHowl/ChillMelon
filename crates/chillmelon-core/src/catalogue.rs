use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

const CATALOGUE_LIMIT: usize = 16 * 1024 * 1024;
const FLAG_LIMIT: usize = 1024 * 1024;

/// The CVR Modding Group catalogue endpoint.
pub const MOD_CATALOGUE_URL: &str = "https://api.cvrmg.com/v1/mods";
/// The maintained assistant's separate marker list endpoint.
pub const MOD_FLAG_LIST_URL: &str = "https://gist.githubusercontent.com/Nirv-git/1963e20d855c401349820a93b4d2639b/raw/cvrModFlags.json";

/// One mod entry from the CVR Modding Group catalogue.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct CatalogueMod {
  #[serde(rename = "_id")]
  pub id: i64,
  #[serde(default)]
  pub name: Option<String>,
  #[serde(default, rename = "uploadDate")]
  pub upload_date: Option<String>,
  pub category: String,
  pub aliases: Vec<String>,
  #[serde(deserialize_with = "deserialize_object_vec")]
  pub versions: Vec<CatalogueVersion>,
}

/// One published version of a catalogue mod.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct CatalogueVersion {
  #[serde(rename = "_version")]
  pub id: i64,
  pub name: String,
  #[serde(rename = "modVersion")]
  pub mod_version: String,
  #[serde(rename = "modType")]
  pub mod_type: String,
  #[serde(default, rename = "fileName")]
  pub file_name: Option<String>,
  pub author: String,
  pub description: String,
  #[serde(rename = "downloadLink")]
  pub download_link: String,
  #[serde(rename = "sourceLink")]
  pub source_link: String,
  #[serde(default)]
  pub changelog: Option<String>,
  #[serde(default)]
  pub hash: Option<String>,
  #[serde(default, rename = "updateDate")]
  pub update_date: Option<String>,
  #[serde(default, rename = "ChilloutVRVersion")]
  pub chillout_vr_version: Option<String>,
  #[serde(default, rename = "loaderVersion")]
  pub loader_version: Option<String>,
  #[serde(default, rename = "gameVersion")]
  pub game_version: serde_json::Value,
  #[serde(default, rename = "approvalStatus")]
  pub approval_status: ApprovalStatus,
}

/// A maintained-client interpretation of a catalogue approval status.
///
/// Recognised values do not prove that a mod is authentic or safe.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ApprovalStatus {
  Good,
  Broken,
  Retired,
  #[default]
  Missing,
  Unknown(i64),
}

impl<'de> Deserialize<'de> for ApprovalStatus {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: serde::Deserializer<'de>,
  {
    let value = Option::<i64>::deserialize(deserializer)?;
    Ok(match value {
      None => Self::Missing,
      Some(1) => Self::Good,
      Some(2) => Self::Broken,
      Some(3) => Self::Retired,
      Some(value) => Self::Unknown(value),
    })
  }
}

/// An error parsing or validating a catalogue response.
#[derive(Debug)]
pub struct CatalogueParseError(serde_json::Error);

impl fmt::Display for CatalogueParseError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(formatter, "invalid catalogue response: {}", self.0)
  }
}

impl Error for CatalogueParseError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    Some(&self.0)
  }
}

/// Parse a catalogue response without fetching, caching, or otherwise changing data.
pub fn parse_mod_catalogue(input: &str) -> Result<Vec<CatalogueMod>, CatalogueParseError> {
  let entries: Vec<ObjectOnly<CatalogueMod>> =
    serde_json::from_str(input).map_err(CatalogueParseError)?;
  Ok(entries.into_iter().map(|entry| entry.0).collect())
}

struct ObjectOnly<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for ObjectOnly<T> {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    struct ObjectVisitor<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
      type Value = ObjectOnly<T>;

      fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object")
      }

      fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(ObjectOnly)
      }
    }

    deserializer.deserialize_map(ObjectVisitor(PhantomData))
  }
}

fn deserialize_object_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
  D: Deserializer<'de>,
  T: Deserialize<'de>,
{
  Vec::<ObjectOnly<T>>::deserialize(deserializer)
    .map(|entries| entries.into_iter().map(|entry| entry.0).collect())
}

/// A successful, validated catalogue snapshot.
#[derive(Clone, Debug)]
pub struct CatalogueSnapshot {
  pub mods: Vec<CatalogueMod>,
  pub last_successful_refresh: SystemTime,
}

/// Outcome for refreshing the catalogue, including stale fallback state.
#[derive(Debug)]
pub enum CatalogueRefreshState {
  Fresh(CatalogueSnapshot),
  Stale {
    snapshot: CatalogueSnapshot,
    refresh_error: CatalogueRefreshError,
  },
  Unavailable {
    refresh_error: CatalogueRefreshError,
    cache_error: Option<CatalogueCacheError>,
  },
}

#[derive(Deserialize)]
struct FlagEntry {
  #[serde(rename = "_id")]
  id: i32,
  flag: i32,
  // Require JSON objects (Serde also accepts positional arrays for plain structs).
  #[serde(flatten)]
  _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

/// Outcome for loading the independent flag list.
#[derive(Debug)]
pub enum FlagListRefreshState {
  /// Raw markers keyed by CatalogueMod::id. Only a fresh list can confirm absence.
  Fresh(BTreeMap<i64, i32>),
  Unavailable(FlagListRefreshError),
}

/// Combined refresh results for catalogue and flag sources.
#[derive(Debug)]
pub struct CatalogueRefreshOutcome {
  pub catalogue: CatalogueRefreshState,
  pub flags: FlagListRefreshState,
}

/// A transport error when fetching a remote response.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RemoteFetchError {
  Request { detail: String },
  UnsupportedScheme { detail: String },
}

impl RemoteFetchError {
  pub fn request(detail: impl Into<String>) -> Self {
    Self::Request {
      detail: detail.into(),
    }
  }

  pub fn unsupported_scheme(detail: impl Into<String>) -> Self {
    Self::UnsupportedScheme {
      detail: detail.into(),
    }
  }
}

impl fmt::Display for RemoteFetchError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Request { detail } => write!(formatter, "{detail}"),
      Self::UnsupportedScheme { detail } => write!(formatter, "{detail}"),
    }
  }
}

impl Error for RemoteFetchError {}

/// A failure refreshing the catalogue from remote data.
#[derive(Debug)]
pub enum CatalogueRefreshError {
  Fetch(RemoteFetchError),
  Parse(CatalogueParseError),
  Superseded,
  CacheWrite { path: PathBuf, source: io::Error },
}

impl fmt::Display for CatalogueRefreshError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Fetch(source) => write!(formatter, "cannot fetch catalogue: {source}"),
      Self::Parse(source) => source.fmt(formatter),
      Self::Superseded => formatter.write_str("a later refresh already updated the cache"),
      Self::CacheWrite { path, source } => {
        write!(
          formatter,
          "cannot replace catalogue cache {}: {source}",
          path.display()
        )
      }
    }
  }
}

impl Error for CatalogueRefreshError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Fetch(source) => Some(source),
      Self::Parse(source) => Some(source),
      Self::Superseded => None,
      Self::CacheWrite { source, .. } => Some(source),
    }
  }
}

/// A failure loading a previously cached catalogue snapshot.
#[derive(Debug)]
pub enum CatalogueCacheError {
  Io {
    action: &'static str,
    path: PathBuf,
    source: io::Error,
  },
  Decode {
    path: PathBuf,
    source: serde_json::Error,
  },
  InvalidTimestamp {
    path: PathBuf,
    seconds: u64,
  },
  InvalidCatalogue(CatalogueParseError),
}

impl fmt::Display for CatalogueCacheError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Io {
        action,
        path,
        source,
      } => {
        write!(formatter, "{action} {}: {source}", path.display())
      }
      Self::Decode { path, source } => {
        write!(
          formatter,
          "invalid catalogue cache format {}: {source}",
          path.display()
        )
      }
      Self::InvalidTimestamp { path, seconds } => write!(
        formatter,
        "catalogue cache {} has an out-of-range refresh timestamp ({seconds} seconds since the Unix epoch)",
        path.display()
      ),
      Self::InvalidCatalogue(source) => write!(formatter, "invalid cached catalogue: {source}"),
    }
  }
}

impl Error for CatalogueCacheError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Io { source, .. } => Some(source),
      Self::Decode { source, .. } => Some(source),
      Self::InvalidTimestamp { .. } => None,
      Self::InvalidCatalogue(source) => Some(source),
    }
  }
}

/// A failure loading the separate flag list.
#[derive(Debug)]
pub enum FlagListRefreshError {
  Fetch(RemoteFetchError),
  Parse(serde_json::Error),
}

impl fmt::Display for FlagListRefreshError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Fetch(source) => write!(formatter, "cannot fetch flag list: {source}"),
      Self::Parse(source) => write!(formatter, "invalid flag list response: {source}"),
    }
  }
}

impl Error for FlagListRefreshError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Fetch(source) => Some(source),
      Self::Parse(source) => Some(source),
    }
  }
}

#[derive(Debug, Deserialize, Serialize)]
struct CachedCataloguePayload {
  #[serde(default)]
  generation: u64,
  last_successful_refresh_unix_seconds: u64,
  #[serde(default)]
  subsec_nanos: u32,
  response: String,
}

/// Check a CLI or GUI refresh destination against game markers and all saved
/// installations, including missing ones. Pass None only when settings are absent.
/// This does not protect against concurrent replacement of a trusted path.
pub fn validate_cache_directory(
  directory: &Path,
  config: Option<&crate::Configuration>,
) -> Result<(), &'static str> {
  use crate::{GameDirectoryError, validate_game_directory};
  const INVALID: &str = "Choose a resolvable cache path outside the game.";
  let cache = resolve_directory(directory).ok_or(INVALID)?;
  if cache.ancestors().any(|dir| {
    matches!(
      validate_game_directory(dir),
      Ok(()) | Err(GameDirectoryError::Io { .. })
    )
  }) {
    return Err(INVALID);
  }
  if let Some(config) = config {
    for installation in config.installations() {
      let game = resolve_directory(installation.path()).ok_or(INVALID)?;
      if cache.starts_with(&game) {
        return Err(INVALID);
      }
      // Missing Windows components have no canonical casing yet.
      #[cfg(windows)]
      if Path::new(&cache.to_str().ok_or(INVALID)?.to_lowercase())
        .starts_with(game.to_str().ok_or(INVALID)?.to_lowercase())
      {
        return Err(INVALID);
      }
    }
  }
  Ok(())
}

fn resolve_directory(directory: &Path) -> Option<PathBuf> {
  let path = std::path::absolute(directory).ok()?;
  for parent in path.ancestors() {
    // Only append missing names, never an unresolved .. or a dangling link.
    match parent.symlink_metadata() {
      Err(err) if err.kind() == io::ErrorKind::NotFound && parent.file_name().is_some() => continue,
      Err(_) => return None,
      Ok(_) => {
        let root = parent.canonicalize().ok()?;
        if !root.is_dir() {
          return None;
        }
        return Some(root.join(path.strip_prefix(parent).ok()?));
      }
    }
  }
  None
}

/// Refresh the catalogue and its independent flag list using HTTPS.
pub fn refresh_catalogue(cache_path: impl AsRef<Path>) -> CatalogueRefreshOutcome {
  refresh_catalogue_with_fetcher_at(cache_path, SystemTime::now(), fetch_https_body)
}

/// Refresh using an injected fetcher and timestamp, for deterministic tests.
pub fn refresh_catalogue_with_fetcher_at<F>(
  cache_path: impl AsRef<Path>,
  refreshed_at: SystemTime,
  mut fetcher: F,
) -> CatalogueRefreshOutcome
where
  F: FnMut(&str) -> Result<String, RemoteFetchError>,
{
  let cache_path = cache_path.as_ref();
  // Apply the same limits to injected fetchers before parsing or caching.
  let mut fetcher = |url: &str| {
    let response = fetcher(url)?;
    check_size(response.len(), response_limit(url))?;
    Ok(response)
  };
  let catalogue = refresh_catalogue_state(cache_path, refreshed_at, &mut fetcher);
  let flags = refresh_flag_state(&mut fetcher);
  CatalogueRefreshOutcome { catalogue, flags }
}

fn response_limit(url: &str) -> usize {
  if url == MOD_FLAG_LIST_URL {
    FLAG_LIMIT
  } else {
    CATALOGUE_LIMIT
  }
}

fn check_size(size: usize, limit: usize) -> Result<(), RemoteFetchError> {
  if size > limit {
    return Err(RemoteFetchError::request(format!(
      "response exceeds the {limit}-byte limit"
    )));
  }
  Ok(())
}

fn read_response(reader: impl Read, limit: usize) -> Result<String, RemoteFetchError> {
  // Content-Length may be absent. Probe one byte past the limit to detect truncation.
  let mut bytes = Vec::new();
  reader
    .take(limit as u64 + 1)
    .read_to_end(&mut bytes)
    .map_err(|source| RemoteFetchError::request(source.to_string()))?;
  check_size(bytes.len(), limit)?;
  String::from_utf8(bytes).map_err(|source| RemoteFetchError::request(source.to_string()))
}

fn refresh_catalogue_state(
  cache_path: &Path,
  refreshed_at: SystemTime,
  fetcher: &mut impl FnMut(&str) -> Result<String, RemoteFetchError>,
) -> CatalogueRefreshState {
  // Reserve before fetching, then release the lock for the entire network request.
  let generation = match reserve_generation(cache_path) {
    Ok(generation) => generation,
    Err(source) => return cache_write_failure(cache_path, source),
  };
  let response = match fetcher(MOD_CATALOGUE_URL) {
    Ok(response) => response,
    Err(source) => return fallback_to_cache(cache_path, CatalogueRefreshError::Fetch(source)),
  };
  let mods = match parse_mod_catalogue(&response) {
    Ok(mods) => mods,
    Err(source) => return fallback_to_cache(cache_path, CatalogueRefreshError::Parse(source)),
  };
  match store_catalogue_cache(cache_path, &response, refreshed_at, generation) {
    Ok(Some(snapshot)) => {
      return CatalogueRefreshState::Stale {
        snapshot,
        refresh_error: CatalogueRefreshError::Superseded,
      };
    }
    Ok(None) => {}
    Err(source) => return cache_write_failure(cache_path, source),
  }
  CatalogueRefreshState::Fresh(CatalogueSnapshot {
    mods,
    last_successful_refresh: refreshed_at,
  })
}

fn cache_write_failure(path: &Path, source: io::Error) -> CatalogueRefreshState {
  fallback_to_cache(
    path,
    CatalogueRefreshError::CacheWrite {
      path: path.to_path_buf(),
      source,
    },
  )
}

fn fallback_to_cache(
  cache_path: &Path,
  refresh_error: CatalogueRefreshError,
) -> CatalogueRefreshState {
  match load_catalogue_cache(cache_path) {
    Ok((_, snapshot)) => CatalogueRefreshState::Stale {
      snapshot,
      refresh_error,
    },
    Err(cache_error) => CatalogueRefreshState::Unavailable {
      refresh_error,
      cache_error: Some(cache_error),
    },
  }
}

fn refresh_flag_state(
  fetcher: &mut impl FnMut(&str) -> Result<String, RemoteFetchError>,
) -> FlagListRefreshState {
  let response = match fetcher(MOD_FLAG_LIST_URL) {
    Ok(response) => response,
    Err(source) => return FlagListRefreshState::Unavailable(FlagListRefreshError::Fetch(source)),
  };
  match serde_json::from_str::<Vec<FlagEntry>>(&response) {
    // Match CVRMelonAssistant's dictionary assignment for repeated IDs.
    Ok(entries) => FlagListRefreshState::Fresh(
      entries
        .into_iter()
        .map(|entry| (i64::from(entry.id), entry.flag))
        .collect(),
    ),
    Err(source) => FlagListRefreshState::Unavailable(FlagListRefreshError::Parse(source)),
  }
}

/// Read and validate a saved snapshot without refreshing it or creating files.
pub fn read_catalogue_cache(path: &Path) -> Result<CatalogueSnapshot, CatalogueCacheError> {
  load_catalogue_cache(path).map(|(_, snapshot)| snapshot)
}

fn load_catalogue_cache(path: &Path) -> Result<(u64, CatalogueSnapshot), CatalogueCacheError> {
  let bytes = fs::read(path).map_err(|source| CatalogueCacheError::Io {
    action: "cannot read catalogue cache",
    path: path.to_path_buf(),
    source,
  })?;
  let payload: CachedCataloguePayload =
    serde_json::from_slice(&bytes).map_err(|source| CatalogueCacheError::Decode {
      path: path.to_path_buf(),
      source,
    })?;
  let mods =
    parse_mod_catalogue(&payload.response).map_err(CatalogueCacheError::InvalidCatalogue)?;
  let seconds = payload.last_successful_refresh_unix_seconds;
  let last_successful_refresh = UNIX_EPOCH
    .checked_add(Duration::from_secs(seconds))
    .filter(|_| payload.subsec_nanos < 1_000_000_000)
    .and_then(|time| time.checked_add(Duration::from_nanos(payload.subsec_nanos.into())))
    .ok_or_else(|| CatalogueCacheError::InvalidTimestamp {
      path: path.to_path_buf(),
      seconds,
    })?;
  Ok((
    payload.generation,
    CatalogueSnapshot {
      mods,
      last_successful_refresh,
    },
  ))
}

fn lock_cache(path: &Path) -> io::Result<(fs::File, Vec<fs::File>)> {
  #[cfg(windows)]
  let guard = if path.ends_with(".chillmelon/cache/catalogue/catalogue.json") {
    let home = path.ancestors().nth(4).ok_or(io::ErrorKind::InvalidInput)?;
    crate::ConfigurationStore::from_home(home)
      .prepare_directory()
      .map_err(io::Error::other)?
  } else {
    Vec::new()
  };
  #[cfg(not(windows))]
  let guard = Vec::new();
  if let Some(parent) = path.parent() {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
      use std::os::unix::fs::DirBuilderExt;
      // The first refresh may create .chillmelon before setup.
      builder.mode(0o700);
    }
    builder.recursive(true).create(parent)?;
  }
  // Lock a stable sibling file: atomic replacement changes the cache file itself.
  // Keep the handle alive through persist, and never unlink the lock file.
  let mut lock_path = path.as_os_str().to_owned();
  lock_path.push(".lock");
  let lock = fs::OpenOptions::new()
    .create(true)
    .truncate(false)
    .read(true)
    .write(true)
    .open(lock_path)?;
  lock.lock()?;
  Ok((lock, guard))
}

// The counter covers in-flight requests too. Only successful writes advance the
// generation in the catalogue, so a failed newer request cannot suppress a success.
fn reserve_generation(path: &Path) -> io::Result<u64> {
  let _lock = lock_cache(path)?;
  let mut counter = path.as_os_str().to_owned();
  counter.push(".sequence");
  let counter = PathBuf::from(counter);
  let previous = match fs::File::open(&counter) {
    Ok(mut file) => {
      let mut bytes = [0; 8];
      file.read_exact(&mut bytes)?;
      u64::from_le_bytes(bytes)
    }
    Err(error) if error.kind() == io::ErrorKind::NotFound => {
      // Recover from a removed counter and accept pre-generation caches.
      match load_catalogue_cache(path) {
        Ok((generation, _)) => generation,
        Err(CatalogueCacheError::Io { source, .. }) if source.kind() != io::ErrorKind::NotFound => {
          return Err(source);
        }
        Err(_) => 0,
      }
    }
    Err(error) => return Err(error),
  };
  let next = previous
    .checked_add(1)
    .ok_or_else(|| io::Error::other("catalogue refresh sequence exhausted"))?;
  replace_file(&counter, &next.to_le_bytes())?;
  Ok(next)
}

// Return the winning snapshot if this request was overtaken.
fn store_catalogue_cache(
  path: &Path,
  response: &str,
  refreshed_at: SystemTime,
  generation: u64,
) -> io::Result<Option<CatalogueSnapshot>> {
  let _lock = lock_cache(path)?;
  match load_catalogue_cache(path) {
    Ok((saved, snapshot)) if saved >= generation => return Ok(Some(snapshot)),
    Err(CatalogueCacheError::Io { source, .. }) if source.kind() != io::ErrorKind::NotFound => {
      return Err(source);
    }
    // Missing, malformed or older snapshots can be replaced.
    _ => {}
  }
  let elapsed = refreshed_at.duration_since(UNIX_EPOCH).unwrap_or_default();
  let payload = CachedCataloguePayload {
    generation,
    last_successful_refresh_unix_seconds: elapsed.as_secs(),
    subsec_nanos: elapsed.subsec_nanos(),
    response: response.to_owned(),
  };
  let serialised = serde_json::to_string(&payload)
    .map_err(|source| io::Error::other(format!("cannot encode catalogue cache: {source}")))?;
  replace_file(path, serialised.as_bytes())?;
  Ok(None)
}

fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
  let temporary_directory = path.parent().unwrap_or_else(|| Path::new("."));
  let mut temporary = tempfile::NamedTempFile::new_in(temporary_directory)?;
  temporary.write_all(bytes)?;
  temporary.as_file().sync_all()?;
  temporary
    .persist(path)
    .map(|_| ())
    .map_err(|error| error.error)
}

fn catalogue_client_builder() -> reqwest::blocking::ClientBuilder {
  reqwest::blocking::Client::builder().https_only(true)
}

fn fetch_https_body(url: &str) -> Result<String, RemoteFetchError> {
  if !url.starts_with("https://") {
    return Err(RemoteFetchError::unsupported_scheme(format!(
      "unsupported URL scheme for catalogue source: {url}"
    )));
  }
  let response = catalogue_client_builder()
    .build()
    .and_then(|client| client.get(url).send())
    .map_err(|source| RemoteFetchError::request(source.to_string()))?;
  if !response.status().is_success() {
    return Err(RemoteFetchError::request(format!(
      "request failed with HTTP status {}",
      response.status()
    )));
  }
  read_response(response, response_limit(url))
}

#[cfg(test)]
mod tests {
  use super::read_response;
  #[test]
  fn catalogue_client_rejects_plain_http_before_connecting() {
    // Exercise the client directly, bypassing the initial URL check.
    let client = super::catalogue_client_builder()
      .no_proxy()
      .build()
      .unwrap();
    let error = client.get("http://127.0.0.1:0/").send().unwrap_err();
    assert!(error.is_builder(), "{error:?}");
  }

  #[test]
  fn response_reader_stops_after_one_excess_byte() {
    let mut input = &b"abcdefgh"[..];
    assert!(read_response(&mut input, 4).is_err());
    assert_eq!(input, b"fgh");
    assert_eq!(read_response(input, 3).unwrap(), "fgh");
  }
}
