use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sigstore_trust_root::{SigstoreInstance, TrustedRoot};
use sigstore_types::{Bundle, Sha256Hash};
use sigstore_verify::{IdentityMatcher, VerificationPolicy, VerificationResult, Verifier};

const CLI_BUNDLE: &str = include_str!("../fixtures/cli-attestation.json");
const CLI_DIGEST: &str = "8aad120b416386b4269ef62c8fdebcad31a70847297817a149daf927edc85548";
const CLI_IDENTITY: &str =
  "https://github.com/cli/cli/.github/workflows/deployment.yml@refs/heads/trunk";
const CLI_REPOSITORY_ID: &str = "212613049";
const ISSUER: &str = "https://token.actions.githubusercontent.com";
const SLSA_V1: &str = "https://slsa.dev/provenance/v1";
const CLI_ASSET_URL: &str =
  "https://github.com/cli/cli/releases/download/v2.50.0/gh_2.50.0_windows_arm64.zip";

fn verifier() -> Verifier {
  let root = TrustedRoot::from_embedded(SigstoreInstance::PublicGood).expect("load trust root");
  Verifier::new(&root).expect("initialise verifier")
}

fn bundle(value: &Value) -> Result<Bundle, String> {
  Bundle::from_json(&value.to_string()).map_err(|error| error.to_string())
}

fn policy(identity: &str, issuer: &str) -> VerificationPolicy {
  VerificationPolicy::new(IdentityMatcher::Uri(identity.to_owned()), issuer)
}

fn check_cli(
  verifier: &Verifier,
  input: &Value,
  digest: &str,
  identity: &str,
  issuer: &str,
) -> Result<VerificationResult, String> {
  let parsed = bundle(input)?;
  let digest = Sha256Hash::from_hex(digest).map_err(|error| error.to_string())?;
  verifier
    .verify(digest, &parsed, &policy(identity, issuer))
    .map_err(|error| error.to_string())
}

fn verified_repository_matches(result: &VerificationResult, expected: &str) -> bool {
  result.certificate_verified()
    && result.certificate().is_some_and(|certificate| {
      certificate
        .ci_claims
        .source_repository_identifier
        .as_deref()
        == Some(expected)
    })
}

fn verified_predicate_matches(verifier: &Verifier, input: &Value, expected: &str) -> bool {
  let Ok(result) = check_cli(verifier, input, CLI_DIGEST, CLI_IDENTITY, ISSUER) else {
    return false;
  };
  if !result.certificate_verified() || !result.tlog_verified() {
    return false;
  }
  let encoded = input["dsseEnvelope"]["payload"]
    .as_str()
    .expect("payload must be present");
  let payload = STANDARD.decode(encoded).expect("valid base64 payload");
  let statement: Value = serde_json::from_slice(&payload).expect("valid in-toto statement");
  statement["predicateType"].as_str() == Some(expected)
}

#[test]
fn github_cli_attestation_verifies_digest_and_certificate_claims() {
  let verifier = verifier();
  let input: Value = serde_json::from_str(CLI_BUNDLE).unwrap();
  let result = check_cli(&verifier, &input, CLI_DIGEST, CLI_IDENTITY, ISSUER)
    .expect("verify authentic GitHub CLI attestation");

  assert!(result.certificate_verified());
  assert!(result.sct_verified());
  assert!(result.tlog_verified());
  assert!(result.identity_policy_checked());
  assert!(result.integrated_time().is_some());
  assert!(verified_repository_matches(&result, CLI_REPOSITORY_ID));
  assert!(!verified_repository_matches(&result, "1477014480"));
  assert!(verified_predicate_matches(&verifier, &input, SLSA_V1));
  assert!(!verified_predicate_matches(
    &verifier,
    &input,
    "https://example.com/other"
  ));
}

#[test]
fn verifier_rejects_wrong_digest_issuer_workflow_and_ref() {
  let verifier = verifier();
  let input: Value = serde_json::from_str(CLI_BUNDLE).unwrap();
  let cases = [
    (
      "wrong digest",
      "0000000000000000000000000000000000000000000000000000000000000000",
      CLI_IDENTITY,
      ISSUER,
    ),
    (
      "wrong issuer",
      CLI_DIGEST,
      CLI_IDENTITY,
      "https://example.com",
    ),
    (
      "wrong workflow",
      CLI_DIGEST,
      "https://github.com/cli/cli/.github/workflows/other.yml@refs/heads/trunk",
      ISSUER,
    ),
    (
      "wrong ref",
      CLI_DIGEST,
      "https://github.com/cli/cli/.github/workflows/deployment.yml@refs/tags/v2.50.0",
      ISSUER,
    ),
  ];
  for (name, digest, identity, issuer) in cases {
    assert!(
      check_cli(&verifier, &input, digest, identity, issuer).is_err(),
      "{name} unexpectedly accepted"
    );
  }
}

#[test]
fn verifier_rejects_tampered_signature_payload_and_transparency_evidence() {
  let verifier = verifier();
  let input: Value = serde_json::from_str(CLI_BUNDLE).unwrap();
  let mut cases = Vec::new();

  let mut signature = input.clone();
  signature["dsseEnvelope"]["signatures"][0]["sig"] = json!("AA==");
  cases.push(("signature", signature));

  let mut payload = input.clone();
  let raw = STANDARD
    .decode(payload["dsseEnvelope"]["payload"].as_str().unwrap())
    .unwrap();
  let mut statement: Value = serde_json::from_slice(&raw).unwrap();
  statement["predicateType"] = json!("https://example.com/other");
  payload["dsseEnvelope"]["payload"] =
    json!(STANDARD.encode(serde_json::to_vec(&statement).unwrap()));
  cases.push(("signed predicate", payload));

  let mut root = input.clone();
  root["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["rootHash"] =
    json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=");
  cases.push(("inclusion root", root));

  let mut checkpoint = input.clone();
  checkpoint["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["checkpoint"]["envelope"] =
    json!("invalid checkpoint");
  cases.push(("checkpoint", checkpoint));

  let mut promise = input.clone();
  promise["verificationMaterial"]["tlogEntries"][0]["inclusionPromise"]["signedEntryTimestamp"] =
    json!("AA==");
  cases.push(("signed entry timestamp", promise));

  let mut time = input.clone();
  let integrated = time["verificationMaterial"]["tlogEntries"][0]["integratedTime"]
    .as_str()
    .unwrap()
    .parse::<u64>()
    .unwrap();
  time["verificationMaterial"]["tlogEntries"][0]["integratedTime"] =
    json!((integrated + 1).to_string());
  cases.push(("integrated time", time));

  let mut missing_proof = input.clone();
  missing_proof["verificationMaterial"]["tlogEntries"][0]
    .as_object_mut()
    .unwrap()
    .remove("inclusionProof");
  cases.push(("missing proof", missing_proof));

  let mut missing_entry = input.clone();
  missing_entry["verificationMaterial"]["tlogEntries"] = json!([]);
  cases.push(("missing log entry", missing_entry));

  for (name, modified) in cases {
    let result = check_cli(&verifier, &modified, CLI_DIGEST, CLI_IDENTITY, ISSUER);
    assert!(result.is_err(), "{name} unexpectedly accepted");
  }
}

#[tokio::test]
#[ignore = "live GitHub release validation; run explicitly"]
async fn verifier_hashes_actual_artifact_bytes() {
  let client = reqwest::Client::builder()
    .https_only(true)
    .timeout(std::time::Duration::from_secs(120))
    .build()
    .expect("create HTTPS client");
  let mut response = client
    .get(CLI_ASSET_URL)
    .send()
    .await
    .expect("download GitHub CLI release artifact")
    .error_for_status()
    .expect("successful artifact response");
  const MAX_SIZE: usize = 20 * 1024 * 1024;
  assert!(
    response
      .content_length()
      .is_none_or(|length| length <= MAX_SIZE as u64),
    "artifact exceeds size limit"
  );
  let mut artifact = Vec::new();
  while let Some(chunk) = response.chunk().await.expect("read artifact response") {
    assert!(
      artifact.len() + chunk.len() <= MAX_SIZE,
      "artifact exceeds size limit"
    );
    artifact.extend_from_slice(&chunk);
  }
  assert!(!artifact.is_empty(), "artifact must not be empty");

  let verifier = verifier();
  let input = Bundle::from_json(CLI_BUNDLE).expect("parse CLI attestation");
  let policy = policy(CLI_IDENTITY, ISSUER);
  let result = verifier
    .verify_reader(artifact.as_slice(), &input, &policy)
    .expect("verify genuine GitHub CLI artifact bytes");
  assert!(result.certificate_verified());
  assert!(result.sct_verified());
  assert!(result.tlog_verified());
  assert!(verified_repository_matches(&result, CLI_REPOSITORY_ID));

  artifact[0] ^= 1;
  assert!(
    verifier
      .verify_reader(artifact.as_slice(), &input, &policy)
      .is_err(),
    "altered artifact unexpectedly accepted"
  );
}
