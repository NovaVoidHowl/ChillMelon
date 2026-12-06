use sigstore_trust_root::{TrustedRoot, TufConfig};

#[tokio::test]
async fn empty_offline_cache_is_rejected() {
  let directory = tempfile::tempdir().expect("create isolated cache");
  let config = TufConfig::production()
    .with_cache_dir(directory.path().to_path_buf())
    .offline();
  assert!(
    TrustedRoot::from_tuf(config).await.is_err(),
    "an empty offline cache must not fall back to embedded trust material"
  );
}

#[tokio::test]
#[ignore = "live TUF release validation; run explicitly"]
async fn live_tuf_cache_can_verify_offline_and_reject_expired_metadata() {
  let directory = tempfile::tempdir().expect("create isolated cache");
  let config = TufConfig::production().with_cache_dir(directory.path().to_path_buf());
  let online = TrustedRoot::from_tuf(config.clone())
    .await
    .expect("fetch and verify current public-good TUF metadata");
  assert!(!online.tlogs.is_empty());

  let offline = TrustedRoot::from_tuf(config.clone().offline())
    .await
    .expect("re-verify cached TUF metadata without network");
  assert_eq!(online.tlogs.len(), offline.tlogs.len());
  assert_eq!(
    online.certificate_authorities.len(),
    offline.certificate_authorities.len()
  );

  let future: jiff::Timestamp = "2100-01-01T00:00:00Z".parse().unwrap();
  let error = TrustedRoot::from_tuf_at(config.offline(), future)
    .await
    .expect_err("expired TUF metadata must be rejected");
  let detail = format!("{error:?}").to_lowercase();
  assert!(
    detail.contains("expir"),
    "expected expiry error, got {detail}"
  );
}
