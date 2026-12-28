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

#[test]
fn refresh_output_failure_preserves_the_cache() {
  struct FlushFails;
  impl std::io::Write for FlushFails {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
      Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
      Err(std::io::ErrorKind::BrokenPipe.into())
    }
  }

  for json in [false, true] {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalogue.json");
    let result = refresh_catalogue_with_fetcher_at(&path, UNIX_EPOCH, |_| {
      Ok(include_str!("../../../chillmelon-core/tests/fixtures/catalogue-valid.json").into())
    });
    let value = refresh_data(result).unwrap();
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    assert_eq!(
      display(writer, Ok(value.clone()), json, true),
      ExitCode::FAILURE
    );
    assert_eq!(
      display(FlushFails, Ok(value), json, true),
      ExitCode::FAILURE
    );
    assert_eq!(read_catalogue_cache(&path).unwrap().mods[0].id, 42);
  }
}

#[test]
fn refresh_checks_the_resolved_cache_before_writing() {
  let temp = tempfile::tempdir().unwrap();
  let root = temp.path();
  let game = root.join("game");
  std::fs::create_dir_all(game.join("ChilloutVR_Data")).unwrap();
  std::fs::write(game.join("ChilloutVR.exe"), []).unwrap();
  assert!(!unsafe_cache_directory(&root.join("new/cache")));
  assert!(!unsafe_cache_directory(&game.join("../safe")));
  assert!(unsafe_cache_directory(&root.join("missing/../game/cache")));
  assert!(!root.join("missing").exists());
  #[cfg(unix)]
  {
    use std::os::unix::fs::symlink;
    symlink(&game, root.join("alias")).unwrap();
    symlink("absent", root.join("broken")).unwrap();
    symlink("loop", root.join("loop")).unwrap();
    for path in ["alias/cache", "broken/cache", "loop/cache"] {
      assert!(unsafe_cache_directory(&root.join(path)), "{path}");
    }
  }
}
