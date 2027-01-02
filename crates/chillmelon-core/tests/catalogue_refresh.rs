#[path = "../../../tests/private.rs"]
pub mod private;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[test]
fn relative_cache_override_works_outside_the_default_home() {
  if std::env::var_os("CM_RELATIVE_CACHE_CHILD").is_none() {
    let cwd = private::tempdir().unwrap();
    assert!(
      std::process::Command::new(std::env::current_exe().unwrap())
        .args([
          "--exact",
          "relative_cache_override_works_outside_the_default_home"
        ])
        .current_dir(cwd.path())
        .env("CM_RELATIVE_CACHE_CHILD", "1")
        .status()
        .unwrap()
        .success()
    );
    return;
  }
  let home = private::tempdir().unwrap();
  let store = chillmelon_core::ConfigurationStore::from_home(home.path());
  let dir = Path::new(".chillmelon/cache/catalogue");
  let guard = store.prepare_catalogue_directory(dir).unwrap();
  assert!(guard.is_empty());
  let path = dir.join("catalogue.json");
  let result =
    refresh_catalogue_with_fetcher_at(&path, test_time(1), |_| Ok(fixture("catalogue-valid.json")));
  assert!(matches!(result.catalogue, CatalogueRefreshState::Fresh(_)));
  assert!(path.is_file());
  assert!(!home.path().join(".chillmelon").exists());
}

#[cfg(windows)]
#[test]
fn first_refresh_protects_only_the_application_tree() {
  for cache in [
    ".chillmelon",
    ".chillmelon/custom",
    ".chillmelon/custom/deep",
    ".chillmelon-old",
    "outside",
  ] {
    let home = private::tempdir().unwrap();
    let store = chillmelon_core::ConfigurationStore::from_home(home.path());
    let dir = home.path().join(cache);
    let inside = Path::new(cache).starts_with(".chillmelon");
    {
      let guard = store.prepare_catalogue_directory(&dir).unwrap();
      assert_eq!(!guard.is_empty(), inside);
      let result =
        refresh_catalogue_with_fetcher_at(dir.join("catalogue.json"), test_time(1), |_| {
          Ok(fixture("catalogue-valid.json"))
        });
      assert!(matches!(result.catalogue, CatalogueRefreshState::Fresh(_)));
    }
    assert_eq!(home.path().join(".chillmelon").exists(), inside);
    store.setup().unwrap();
  }
}

#[cfg(windows)]
#[test]
fn first_refresh_protects_default_across_drive_prefixes() {
  for verbatim_home in [false, true] {
    let home = private::tempdir().unwrap();
    let verbatim = fs::canonicalize(home.path()).unwrap();
    let ordinary = Path::new(verbatim.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
    let (root, cache_root) = if verbatim_home {
      (verbatim.as_path(), ordinary)
    } else {
      (ordinary, verbatim.as_path())
    };
    let store = chillmelon_core::ConfigurationStore::from_home(root);
    let dir = cache_root.join(r".ChillMelon\Cache\Catalogue");
    {
      let guard = store.prepare_catalogue_directory(&dir).unwrap();
      assert!(!guard.is_empty());
      let result =
        refresh_catalogue_with_fetcher_at(dir.join("catalogue.json"), test_time(1), |_| {
          Ok(fixture("catalogue-valid.json"))
        });
      assert!(matches!(result.catalogue, CatalogueRefreshState::Fresh(_)));
    }
    store.setup().unwrap();
  }
}

#[cfg(windows)]
#[test]
fn first_refresh_protects_default_storage_and_refuses_unsafe_reuse() {
  let home = private::tempdir().unwrap();
  let store = chillmelon_core::ConfigurationStore::from_home(home.path());
  let path = home
    .path()
    .join(".ChillMelon/Cache/Catalogue/catalogue.json");
  let refresh = |path: &Path| {
    let _guard = store
      .prepare_catalogue_directory(path.parent().unwrap())
      .unwrap();
    refresh_catalogue_with_fetcher_at(path, test_time(1), |_| Ok(fixture("catalogue-valid.json")))
      .catalogue
  };
  assert!(matches!(refresh(&path), CatalogueRefreshState::Fresh(_)));
  assert!(!home.path().join(".chillmelon/config.yaml").exists());
  store.setup().unwrap();
  assert!(
    std::process::Command::new("icacls")
      .arg(home.path().join(".chillmelon"))
      .args(["/grant", "*S-1-1-0:W"])
      .status()
      .unwrap()
      .success()
  );
  let shared = home.path().join("custom/.chillmelon");
  fs::create_dir_all(&shared).unwrap();
  assert!(
    std::process::Command::new("icacls")
      .arg(&shared)
      .args(["/grant", "*S-1-1-0:W"])
      .status()
      .unwrap()
      .success()
  );
  for root in ["custom", "missing/parent"] {
    let custom = home
      .path()
      .join(root)
      .join(".chillmelon/cache/catalogue/catalogue.json");
    assert!(matches!(refresh(&custom), CatalogueRefreshState::Fresh(_)));
  }
  let before = fs::read(&path).unwrap();
  assert!(
    store
      .prepare_catalogue_directory(path.parent().unwrap())
      .is_err()
  );
  assert_eq!(before, fs::read(path).unwrap());
  assert!(matches!(
    refresh(&home.path().join("custom/catalogue.json")),
    CatalogueRefreshState::Fresh(_)
  ));
}

use chillmelon_core::{
  CatalogueCacheError, CatalogueRefreshError, CatalogueRefreshState, FlagListRefreshError,
  FlagListRefreshState, MOD_CATALOGUE_URL, MOD_FLAG_LIST_URL, RemoteFetchError,
  refresh_catalogue_with_fetcher_at,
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
fn refresh_caches_catalogue_and_matches_raw_flags_by_mod_id() {
  let temporary = private::tempdir().unwrap();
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

  let id = match result.catalogue {
    CatalogueRefreshState::Fresh(snapshot) => {
      assert_eq!(snapshot.mods.len(), 1);
      assert_eq!(snapshot.last_successful_refresh, refreshed_at);
      snapshot.mods[0].id
    }
    other => panic!("expected fresh catalogue, got {other:?}"),
  };
  match result.flags {
    FlagListRefreshState::Fresh(flags) => {
      assert_eq!(flags.get(&id), Some(&9876));
      assert_eq!(flags.get(&17), Some(&1));
      assert_eq!(flags.get(&99), None);
    }
    other => panic!("expected fresh flags, got {other:?}"),
  }
  assert!(cache_path.is_file());
}

#[test]
fn refresh_reports_malformed_catalogue_response_when_no_cache_exists() {
  let temporary = private::tempdir().unwrap();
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
  let temporary = private::tempdir().unwrap();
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
fn positional_catalogue_entries_do_not_replace_a_valid_cache() {
  let temporary = private::tempdir().unwrap();
  let cache_path = temporary.path().join("catalogue-cache.json");
  let first = refresh_catalogue_with_fetcher_at(&cache_path, test_time(100), |url| {
    if url == MOD_CATALOGUE_URL {
      Ok(fixture("catalogue-valid.json"))
    } else {
      Ok(fixture("flags-valid.json"))
    }
  });
  assert!(matches!(first.catalogue, CatalogueRefreshState::Fresh(_)));
  let before = fs::read(&cache_path).unwrap();
  let second = refresh_catalogue_with_fetcher_at(&cache_path, test_time(200), |url| {
    if url == MOD_CATALOGUE_URL {
      Ok(r#"[[42,null,null,"Utilities",[],[]]]"#.to_owned())
    } else {
      Ok(fixture("flags-valid.json"))
    }
  });
  assert!(matches!(
    second.catalogue,
    CatalogueRefreshState::Stale { .. }
  ));
  assert_eq!(fs::read(&cache_path).unwrap(), before);
}

#[test]
fn refresh_reports_failure_when_service_fails_and_cache_is_missing() {
  let temporary = private::tempdir().unwrap();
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
  let temporary = private::tempdir().unwrap();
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
  let temporary = private::tempdir().unwrap();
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

#[test]
fn malformed_flags_leave_a_fresh_cached_catalogue() {
  for body in [
    "[",
    "null",
    "{}",
    "[[42,1]]",
    r#"[{"_id":42,"flag":2147483648}]"#,
    "[{}]",
    r#"[{"_id":42}]"#,
    r#"[{"flag":1}]"#,
    r#"[{"_id":"42","flag":1}]"#,
    r#"[{"_id":42,"flag":1.5}]"#,
    r#"[{"_id":42,"flag":1},{"_id":17,"flag":null}]"#,
  ] {
    let temporary = private::tempdir().unwrap();
    let cache = temporary.path().join("catalogue.json");
    let result = refresh_catalogue_with_fetcher_at(&cache, test_time(1), |url| {
      Ok(match url {
        MOD_CATALOGUE_URL => fixture("catalogue-valid.json"),
        MOD_FLAG_LIST_URL => body.to_owned(),
        _ => panic!("unexpected URL"),
      })
    });
    assert!(matches!(result.catalogue, CatalogueRefreshState::Fresh(_)));
    assert!(cache.is_file());
    assert!(
      matches!(
        result.flags,
        FlagListRefreshState::Unavailable(FlagListRefreshError::Parse(_))
      ),
      "{body}"
    );
  }
}

#[test]
fn last_flag_wins_even_when_the_catalogue_is_unavailable() {
  let temporary = private::tempdir().unwrap();
  let result =
    refresh_catalogue_with_fetcher_at(temporary.path().join("cache"), test_time(1), |url| {
      if url == MOD_FLAG_LIST_URL {
        Ok(r#"[{"_id":42,"flag":1},{"_id":42,"flag":-7,"extra":true}]"#.into())
      } else {
        Err(RemoteFetchError::request("offline"))
      }
    });
  let FlagListRefreshState::Fresh(flags) = result.flags else {
    panic!("expected flags")
  };
  assert_eq!(flags.get(&42), Some(&-7));
}

#[test]
fn fallback_rejects_an_out_of_range_cache_timestamp() {
  let temporary = private::tempdir().unwrap();
  let cache = temporary.path().join("catalogue.json");
  let payload = serde_json::json!({
    "last_successful_refresh_unix_seconds": u64::MAX,
    "response": fixture("catalogue-valid.json"),
  });
  fs::write(&cache, payload.to_string()).unwrap();

  let result = refresh_catalogue_with_fetcher_at(&cache, test_time(100), |_| {
    Err(RemoteFetchError::request("offline"))
  });
  assert!(matches!(
    result.catalogue,
    CatalogueRefreshState::Unavailable {
      cache_error: Some(CatalogueCacheError::InvalidTimestamp {
        seconds: u64::MAX,
        ..
      }),
      ..
    }
  ));
}

#[test]
fn oversized_responses_fail_independently() {
  let temporary = private::tempdir().unwrap();
  let cache = temporary.path().join("catalogue.json");
  let first = refresh_catalogue_with_fetcher_at(&cache, test_time(1), |url| {
    if url == MOD_CATALOGUE_URL {
      Ok(fixture("catalogue-valid.json"))
    } else {
      Ok(format!("[]{}", " ".repeat(1024 * 1024)))
    }
  });
  assert!(matches!(first.catalogue, CatalogueRefreshState::Fresh(_)));
  let FlagListRefreshState::Unavailable(FlagListRefreshError::Fetch(error)) = first.flags else {
    panic!("expected oversized flag response");
  };
  assert!(error.to_string().contains("exceeds"));
  let before = fs::read(&cache).unwrap();
  let second = refresh_catalogue_with_fetcher_at(&cache, test_time(2), |url| {
    if url == MOD_CATALOGUE_URL {
      Ok(format!("[]{}", " ".repeat(16 * 1024 * 1024)))
    } else {
      Ok("[]".into())
    }
  });
  let CatalogueRefreshState::Stale {
    snapshot,
    refresh_error,
  } = second.catalogue
  else {
    panic!("expected stale catalogue");
  };
  assert!(refresh_error.to_string().contains("exceeds"));
  assert_eq!(snapshot.last_successful_refresh, test_time(1));
  assert_eq!(fs::read(cache).unwrap(), before);
  assert!(matches!(second.flags, FlagListRefreshState::Fresh(_)));
}

#[test]
fn older_refresh_cannot_replace_newer_process_result() {
  const CHILD_CACHE: &str = "CHILLMELON_TEST_CHILD_CACHE";
  let newer = test_time(10) + Duration::from_millis(700);
  if let Some(cache) = std::env::var_os(CHILD_CACHE) {
    let result = refresh_catalogue_with_fetcher_at(cache, newer, |url| {
      if url == MOD_CATALOGUE_URL {
        Ok(fixture("catalogue-valid.json"))
      } else {
        Ok("[]".into())
      }
    });
    assert!(matches!(result.catalogue, CatalogueRefreshState::Fresh(_)));
    return;
  }

  let temporary = private::tempdir().unwrap();
  let cache = temporary.path().join("catalogue.json");
  let older = test_time(20) + Duration::from_millis(100);
  let late = refresh_catalogue_with_fetcher_at(&cache, older, |url| {
    if url == MOD_CATALOGUE_URL {
      let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
          "--exact",
          "older_refresh_cannot_replace_newer_process_result",
        ])
        .env(CHILD_CACHE, &cache)
        .status()
        .unwrap();
      assert!(status.success());
    }
    Ok("[]".into())
  });
  assert!(matches!(
    late.catalogue,
    CatalogueRefreshState::Stale {
      refresh_error: CatalogueRefreshError::Superseded,
      ..
    }
  ));
  let offline = refresh_catalogue_with_fetcher_at(&cache, test_time(11), |_| {
    Err(RemoteFetchError::request("offline"))
  });
  let CatalogueRefreshState::Stale { snapshot, .. } = offline.catalogue else {
    panic!("expected cached catalogue");
  };
  assert_eq!(snapshot.last_successful_refresh, newer);
  assert_eq!(snapshot.mods[0].id, 42);
}

#[test]
fn later_refresh_wins_after_clock_moves_backwards() {
  let temporary = private::tempdir().unwrap();
  let cache = temporary.path().join("catalogue.json");
  let first = refresh_catalogue_with_fetcher_at(&cache, test_time(200), |_| Ok("[]".into()));
  assert!(matches!(first.catalogue, CatalogueRefreshState::Fresh(_)));
  let second = refresh_catalogue_with_fetcher_at(&cache, test_time(100), |url| {
    if url == MOD_CATALOGUE_URL {
      Ok(fixture("catalogue-valid.json"))
    } else {
      Ok("[]".into())
    }
  });
  assert!(matches!(second.catalogue, CatalogueRefreshState::Fresh(_)));
  let offline = refresh_catalogue_with_fetcher_at(&cache, test_time(101), |_| {
    Err(RemoteFetchError::request("offline"))
  });
  let CatalogueRefreshState::Stale { snapshot, .. } = offline.catalogue else {
    panic!("expected the second catalogue");
  };
  assert_eq!(snapshot.last_successful_refresh, test_time(100));
  assert_eq!(snapshot.mods[0].id, 42);
}

#[test]
fn overlapping_refreshes_with_equal_times_commit_in_request_order() {
  let temporary = private::tempdir().unwrap();
  let cache = temporary.path().join("catalogue.json");
  let (started, waiting) = std::sync::mpsc::channel();
  let (release, resume) = std::sync::mpsc::channel();
  let timeout = Duration::from_secs(10);
  std::thread::scope(|scope| {
    let path = &cache;
    let first = scope.spawn(move || {
      refresh_catalogue_with_fetcher_at(path, test_time(1), |url| {
        if url == MOD_CATALOGUE_URL {
          started.send(()).unwrap();
          resume.recv_timeout(timeout).unwrap();
        }
        Ok("[]".into())
      })
    });
    let mut first = Some(first);
    waiting.recv_timeout(timeout).unwrap();
    let second = refresh_catalogue_with_fetcher_at(path, test_time(1), |url| {
      if url == MOD_CATALOGUE_URL {
        release.send(()).unwrap();
        assert!(matches!(
          first.take().unwrap().join().unwrap().catalogue,
          CatalogueRefreshState::Fresh(_)
        ));
        Ok(fixture("catalogue-valid.json"))
      } else {
        Ok("[]".into())
      }
    });
    assert!(matches!(second.catalogue, CatalogueRefreshState::Fresh(_)));
  });
}

#[test]
fn invalid_utf8_cache_without_sequence_can_be_replaced() {
  check_invalid_utf8_recovery(false);
}

#[test]
fn invalid_utf8_cache_with_sequence_can_be_replaced() {
  check_invalid_utf8_recovery(true);
}

fn check_invalid_utf8_recovery(with_sequence: bool) {
  let temporary = private::tempdir().unwrap();
  let cache = temporary.path().join("catalogue.json");
  if with_sequence {
    let initial = refresh_catalogue_with_fetcher_at(&cache, test_time(1), |_| Ok("[]".into()));
    assert!(matches!(initial.catalogue, CatalogueRefreshState::Fresh(_)));
  }
  fs::write(&cache, [0xff, 0xfe]).unwrap();
  let result = refresh_catalogue_with_fetcher_at(&cache, test_time(2), |url| {
    if url == MOD_CATALOGUE_URL {
      Ok(fixture("catalogue-valid.json"))
    } else {
      Ok("[]".into())
    }
  });
  assert!(matches!(result.catalogue, CatalogueRefreshState::Fresh(_)));
  let offline = refresh_catalogue_with_fetcher_at(&cache, test_time(3), |_| {
    Err(RemoteFetchError::request("offline"))
  });
  let CatalogueRefreshState::Stale { snapshot, .. } = offline.catalogue else {
    panic!("expected the repaired cache");
  };
  assert_eq!(snapshot.last_successful_refresh, test_time(2));
  assert_eq!(snapshot.mods[0].id, 42);
}

#[test]
fn refresh_checks_the_resolved_cache_before_writing() {
  let temp = private::tempdir().unwrap();
  let root = temp.path();
  let safe = |path: &Path| chillmelon_core::validate_cache_directory(path, None).is_ok();
  let game = root.join("game");
  std::fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
  std::fs::write(game.join("ChilloutVR.exe"), []).unwrap();
  assert!(safe(&root.join("new/cache")));
  assert!(safe(&game.join("../safe")));
  assert!(!safe(&root.join("missing/../game/cache")));
  assert!(!root.join("missing").exists());
  #[cfg(unix)]
  {
    use std::os::unix::fs::symlink;
    symlink(&game, root.join("alias")).unwrap();
    symlink("absent", root.join("broken")).unwrap();
    symlink("loop", root.join("loop")).unwrap();
    for path in ["alias/cache", "broken/cache", "loop/cache"] {
      assert!(!safe(&root.join(path)), "{path}");
    }
  }
}

#[test]
fn registered_paths_are_protected_even_when_missing() {
  let temp = private::tempdir().unwrap();
  let root = temp.path();
  let yaml = root.join("config.yaml");
  let check = |game: &Path, cache: &Path| {
    private::write_config(&yaml, format!("version: 1\ninstallations:\n  - id: 11111111-1111-4111-8111-111111111111\n    name: Main\n    path: '{}'\n", game.display())).unwrap();
    let config = chillmelon_core::load_configuration(&yaml).unwrap();
    chillmelon_core::validate_cache_directory(cache, Some(&config))
  };
  let game = root.join("game");
  assert!(check(&game, &game).is_err());
  assert!(check(&game, &game.join("new/cache")).is_err());
  assert!(check(&game, &root.join("game2")).is_ok());
  assert!(!game.exists());
  fs::create_dir(&game).unwrap();
  #[cfg(unix)]
  {
    let alias = root.join("alias");
    std::os::unix::fs::symlink(&game, &alias).unwrap();
    assert!(check(&alias, &game.join("cache")).is_err());
    assert!(check(&game, &alias.join("cache")).is_err());
    std::os::unix::fs::symlink("absent", root.join("broken")).unwrap();
    assert!(check(&root.join("broken"), &root.join("safe")).is_err());
  }
}
