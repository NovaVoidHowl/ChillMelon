use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chillmelon_core::{
  CatalogueRefreshState, FlagListRefreshState, MOD_CATALOGUE_URL, MOD_FLAG_LIST_URL,
  RemoteFetchError, refresh_catalogue_with_fetcher_at,
};

fn test_time(seconds: u64) -> SystemTime {
  UNIX_EPOCH + Duration::from_secs(seconds)
}

fn fixture(path: &str) -> String {
  fs::read_to_string(
    Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("tests")
      .join("fixtures")
      .join(path),
  )
  .unwrap()
}

#[test]
fn refresh_successfully_fetches_and_caches_catalogue_and_flags() {
  let temporary = tempfile::tempdir().unwrap();
  let cache_path = temporary.path().join("catalogue-cache.json");
  let refreshed_at = test_time(1_234_567);
  let catalogue_fixture = fixture("catalogue-valid.json");
  let flag_fixture = fixture("flags-valid.json");

  let result = refresh_catalogue_with_fetcher_at(&cache_path, refreshed_at, |url| {
    if url == MOD_CATALOGUE_URL {
      return Ok(catalogue_fixture.clone());
    }
    if url == MOD_FLAG_LIST_URL {
      return Ok(flag_fixture.clone());
    }
    Err(RemoteFetchError::unsupported_scheme("unexpected test URL"))
  });

  match result.catalogue {
    CatalogueRefreshState::Fresh(snapshot) => {
      assert_eq!(snapshot.mods.len(), 1);
      assert_eq!(snapshot.last_successful_refresh, refreshed_at);
    }
    other => panic!("expected fresh catalogue, got {other:?}"),
  }
  match result.flags {
    FlagListRefreshState::Fresh(flags) => {
      assert_eq!(flags["42"]["label"], "Synthetic Marker");
    }
    other => panic!("expected fresh flags, got {other:?}"),
  }
  assert!(cache_path.is_file());
}

#[test]
fn refresh_reports_malformed_catalogue_response_when_no_cache_exists() {
  let temporary = tempfile::tempdir().unwrap();
  let cache_path = temporary.path().join("catalogue-cache.json");
  let malformed_fixture = fixture("catalogue-malformed.json");
  let flag_fixture = fixture("flags-valid.json");

  let result = refresh_catalogue_with_fetcher_at(&cache_path, test_time(50), |url| {
    if url == MOD_CATALOGUE_URL {
      return Ok(malformed_fixture.clone());
    }
    if url == MOD_FLAG_LIST_URL {
      return Ok(flag_fixture.clone());
    }
    Err(RemoteFetchError::unsupported_scheme("unexpected test URL"))
  });

  match result.catalogue {
    CatalogueRefreshState::Unavailable {
      refresh_error,
      cache_error,
    } => {
      assert!(
        refresh_error
          .to_string()
          .contains("invalid catalogue response")
      );
      assert!(cache_error.is_some());
    }
    other => panic!("expected unavailable catalogue, got {other:?}"),
  }
}

#[test]
fn refresh_uses_valid_cache_as_stale_when_catalogue_service_fails() {
  let temporary = tempfile::tempdir().unwrap();
  let cache_path = temporary.path().join("catalogue-cache.json");
  let first_refresh = test_time(100);
  let catalogue_fixture = fixture("catalogue-valid.json");
  let flag_fixture = fixture("flags-valid.json");

  let first = refresh_catalogue_with_fetcher_at(&cache_path, first_refresh, |url| {
    if url == MOD_CATALOGUE_URL {
      return Ok(catalogue_fixture.clone());
    }
    if url == MOD_FLAG_LIST_URL {
      return Ok(flag_fixture.clone());
    }
    Err(RemoteFetchError::unsupported_scheme("unexpected test URL"))
  });
  assert!(matches!(first.catalogue, CatalogueRefreshState::Fresh(_)));

  let second = refresh_catalogue_with_fetcher_at(&cache_path, test_time(200), |url| {
    if url == MOD_CATALOGUE_URL {
      return Err(RemoteFetchError::request("catalogue service unavailable"));
    }
    if url == MOD_FLAG_LIST_URL {
      return Ok(flag_fixture.clone());
    }
    Err(RemoteFetchError::unsupported_scheme("unexpected test URL"))
  });

  match second.catalogue {
    CatalogueRefreshState::Stale {
      snapshot,
      refresh_error,
    } => {
      assert_eq!(snapshot.mods.len(), 1);
      assert_eq!(snapshot.last_successful_refresh, first_refresh);
      assert!(
        refresh_error
          .to_string()
          .contains("catalogue service unavailable")
      );
    }
    other => panic!("expected stale catalogue, got {other:?}"),
  }
}

#[test]
fn refresh_reports_failure_when_service_fails_and_cache_is_missing() {
  let temporary = tempfile::tempdir().unwrap();
  let cache_path = temporary.path().join("catalogue-cache.json");
  let flag_fixture = fixture("flags-valid.json");

  let result = refresh_catalogue_with_fetcher_at(&cache_path, test_time(100), |url| {
    if url == MOD_CATALOGUE_URL {
      return Err(RemoteFetchError::request("catalogue endpoint timed out"));
    }
    if url == MOD_FLAG_LIST_URL {
      return Ok(flag_fixture.clone());
    }
    Err(RemoteFetchError::unsupported_scheme("unexpected test URL"))
  });

  match result.catalogue {
    CatalogueRefreshState::Unavailable { .. } => {}
    other => panic!("expected unavailable catalogue, got {other:?}"),
  }
}

#[test]
fn refresh_reports_failure_when_cache_write_fails_and_no_cache_exists() {
  let temporary = tempfile::tempdir().unwrap();
  let cache_path = temporary.path().join("catalogue-cache-directory");
  let catalogue_fixture = fixture("catalogue-valid.json");
  let flag_fixture = fixture("flags-valid.json");
  fs::create_dir(&cache_path).unwrap();

  let result = refresh_catalogue_with_fetcher_at(&cache_path, test_time(100), |url| {
    if url == MOD_CATALOGUE_URL {
      return Ok(catalogue_fixture.clone());
    }
    if url == MOD_FLAG_LIST_URL {
      return Ok(flag_fixture.clone());
    }
    Err(RemoteFetchError::unsupported_scheme("unexpected test URL"))
  });

  match result.catalogue {
    CatalogueRefreshState::Unavailable {
      refresh_error,
      cache_error,
    } => {
      assert!(
        refresh_error
          .to_string()
          .contains("cannot replace catalogue cache")
      );
      assert!(cache_error.is_some());
    }
    other => panic!("expected unavailable catalogue, got {other:?}"),
  }
}

#[test]
fn flag_list_failure_does_not_hide_successful_catalogue_refresh() {
  let temporary = tempfile::tempdir().unwrap();
  let cache_path = temporary.path().join("catalogue-cache.json");
  let catalogue_fixture = fixture("catalogue-valid.json");
  let mut calls = BTreeMap::<String, usize>::new();

  let result = refresh_catalogue_with_fetcher_at(&cache_path, test_time(100), |url| {
    *calls.entry(url.to_owned()).or_default() += 1;
    if url == MOD_CATALOGUE_URL {
      return Ok(catalogue_fixture.clone());
    }
    if url == MOD_FLAG_LIST_URL {
      return Err(RemoteFetchError::request("flag list endpoint unavailable"));
    }
    Err(RemoteFetchError::unsupported_scheme("unexpected test URL"))
  });

  assert!(matches!(result.catalogue, CatalogueRefreshState::Fresh(_)));
  match result.flags {
    FlagListRefreshState::Unavailable(error) => {
      assert!(error.to_string().contains("flag list endpoint unavailable"));
    }
    other => panic!("expected unavailable flags, got {other:?}"),
  }
  assert_eq!(calls.get(MOD_CATALOGUE_URL), Some(&1));
  assert_eq!(calls.get(MOD_FLAG_LIST_URL), Some(&1));
}
