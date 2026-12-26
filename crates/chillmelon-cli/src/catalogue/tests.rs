use super::*;
use chillmelon_core::{MOD_CATALOGUE_URL, RemoteFetchError, refresh_catalogue_with_fetcher_at};
use std::time::UNIX_EPOCH;

#[test]
fn flags_and_catalogue_fail_independently() {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("catalogue.json");
  let fetch = |mods: bool, flags: bool| {
    refresh_catalogue_with_fetcher_at(&path, UNIX_EPOCH, |url| {
      match (url == MOD_CATALOGUE_URL, mods, flags) {
        (true, true, _) => {
          Ok(include_str!("../../../chillmelon-core/tests/fixtures/catalogue-valid.json").into())
        }
        (false, _, true) => Ok(r#"[{"_id":42,"flag":0}]"#.into()),
        _ => Err(RemoteFetchError::request("offline")),
      }
    })
  };
  assert!(refresh_data(fetch(false, false)).is_err());
  let fresh = refresh_data(fetch(true, false)).unwrap();
  assert_eq!(fresh["state"], "fresh");
  assert_eq!(fresh["flags"], "unknown");
  assert!(fresh["mods"][0]["flag"].is_null());
  assert!(fresh["flag_error"].as_str().unwrap().contains("offline"));
  let stale = refresh_data(fetch(false, true)).unwrap();
  assert_eq!(stale["state"], "stale");
  assert_eq!(stale["mods"][0]["flag"], 0);
  assert!(stale["refresh_error"].as_str().unwrap().contains("offline"));
}
