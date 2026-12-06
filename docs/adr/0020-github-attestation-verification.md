# 0020: GitHub artifact attestation verification

- Status: Accepted
- Date: 2026-11-29

## Context

[ADR 0018](0018-standalone-updates.md) requires proof that each standalone update artifact was produced by the
expected GitHub release workflow, in addition to the independently approved SHA-256 hash in
[ADR 0019](0019-update-approval-manifest.md). GitHub documents artifact attestations as Sigstore-signed provenance
and recommends verifying the signature, timestamp evidence and signer identity. GitHub also warns that attestations
establish provenance, not that the source code or build is safe.

The project is a public GitHub repository. Its repository ID is `1477014480`. GitHub's repository-scoped REST
endpoint can look up attestations by subject digest and returns the repository ID and a bundle URL. The bundle URL
is a temporary access URL and must not be logged or persisted.

An in-process Rust verifier must support Sigstore bundle verification, digest matching, certificate policies and a
Sigstore public-good trust root backed by TUF. Its suitability for verifying GitHub-generated artifact attestations
must be demonstrated before production use.

## Decision

### Required trust policy

Accept an update only when the exact downloaded artifact passes all of these checks:

- The artifact's locally calculated SHA-256 digest matches both the AWS-approved artifact record and a subject in the
  verified attestation.
- The attestation uses the `https://slsa.dev/provenance/v1` predicate type.
- The Sigstore signature, certificate chain, integrated timestamp and transparency-log evidence verify against the
  Sigstore public-good trust root.
- The certificate's OIDC issuer is exactly `https://token.actions.githubusercontent.com`.
- The signed source-repository identifier is exactly `1477014480`, corresponding to `NovaVoidHowl/ChillMelon`.
  Also require the GitHub API response's repository ID to match. Do not rely on a repository name alone, since a
  repository can be renamed or another repository can later use the same name.
- The signer is the designated release workflow in the ChillMelon repository, with the expected workflow path and a
  release-tag ref. Select the workflow path and exact tag naming policy alongside the release CI design; do not
  accept arbitrary workflows from the repository.

Treat all other claims, bundle fields, API metadata and downloaded data as untrusted until their relevant signatures
and constraints have been verified. In particular, do not use workflow-controlled predicate fields as a substitute
for the signed certificate identity, subject digest, or separate AWS approval.

### Rust implementation gate

Evaluate in-process Rust verifiers with only the required verification and trust-root features enabled. The
prototype must demonstrate a safe check of the signed numeric repository identifier as well as the issuer and
workflow identity; do not silently replace the repository-ID requirement with a repository-name check.

Before enabling self-update, build a prototype that:

1. Retrieves a real public GitHub attestation bundle by artifact SHA-256 through the repository-scoped API and checks
   the API repository ID against `1477014480`.
2. Downloads the temporary bundle URL securely, with HTTPS only, bounded response size and timeouts, an explicit
   reviewed host/redirect policy, and no logging or persistence of the signed URL.
3. Verifies a GitHub-produced bundle under the complete policy above, including the release workflow identity and
   exact subject digest.
4. Cross-checks the result against `gh attestation verify` during development. Do not require the GitHub CLI at
   runtime and do not silently fall back to it.
5. Demonstrates trusted-root initialization, updates, secure local caching, expired metadata and offline behaviour
   on Linux and Windows.
6. Rejects tampered artifacts and bundles, wrong repository IDs, issuers, workflows, refs or predicate types, missing
   transparency evidence, stale trust data and malformed API responses.

Use local fixtures for repeatable automated tests; live GitHub and Sigstore checks are a release-validation step, not
a test-suite dependency. If no in-process Rust implementation can satisfy the policy reliably, keep automatic updates
disabled until a suitable verifier is selected. Manual installation remains available.

### Initial evaluation

An isolated Linux experiment tested `sigstore` 0.15.1 with the `verify`, `sigstore-trust-root` and `rustls-tls`
features. It used the public `cli/cli` v2.50.0 `artifact.zip` and its GitHub attestation, without executing the
artifact. Offline `gh attestation verify` 2.106.0 accepted the artifact and bundle using a trusted root obtained with
`gh attestation trusted-root`. The verified certificate identified repository ID `212613049` and workflow
`.github/workflows/deployment.yml` at `refs/heads/trunk`; the predicate was SLSA provenance v1. This is not a
ChillMelon release-tag test.

The `sigstore` 0.15.1 verifier rejected that same genuine bundle with a transparency consistency error. The Rekor
envelope hash matches an envelope containing an empty `keyid` field, whereas that field is absent from the bundled
envelope and the crate's re-serialisation. The crate separately rejected a wrong artifact, issuer, workflow,
signature and missing inclusion proof; these rejections alone do not demonstrate complete verification.

A separate GitHub attestation fixture shipped with the crate was accepted using its recorded subject digest and
certificate identity. The actual artifact was not checked in this second test. In offline mode, the verifier still
accepted the fixture when its inclusion-proof root, signed entry timestamp, or integrated time were individually
altered. Its source explicitly marks Merkle inclusion and signed entry timestamp verification as unimplemented.
For comparison, GitHub CLI rejected the corresponding individual alterations to the `cli/cli` bundle.

These results disqualify `sigstore` 0.15.1 alone from satisfying the required policy. Keep self-updates disabled
until an in-process verifier demonstrably implements all required checks. This experiment did not validate the
signed numeric repository-ID policy, ChillMelon's future workflow, Windows, expired trust metadata or AWS approval.

### Follow-up: `sigstore-verify` 0.18.0

An isolated Linux prototype tested the newer modular `sigstore-verify` 0.18.0 API against the same public
`cli/cli` v2.50.0 Windows ARM64 release asset and repository-scoped GitHub attestation. The downloaded ZIP was not
executed. Its SHA-256 was `8aad120b416386b4269ef62c8fdebcad31a70847297817a149daf927edc85548`, and the API response's
repository ID was checked as `212613049`.

The verifier accepted the actual artifact bytes with both the embedded Sigstore public-good trust root and a
current root fetched and validated through TUF. The returned result reported the certificate chain, SCT, exact
workflow identity, OIDC issuer, integrated time and transparency log as verified. This is the correct trust root
for this public Rekor-backed bundle. The GitHub-specific root embedded in the crate has no Rekor logs and rejects
this bundle with an unknown-log error.
The same artifact and bundle had also passed the earlier offline `gh attestation verify` 2.106.0 cross-check.

The prototype rejected a wrong artifact digest and altered artifact bytes, wrong issuer, workflow or ref, altered
signature, missing or tampered inclusion proof, tampered signed entry timestamp, altered integrated time, and a
modified DSSE predicate payload. It decoded the verified DSSE payload and confirmed the predicate type is
`https://slsa.dev/provenance/v1`. The library does not itself enforce the required predicate type, so the updater
must check it after successful signature verification. Likewise, the certificate's verified CI claims expose the
numeric repository identifier; an application-level check accepted `212613049` and rejected ChillMelon's expected
ID `1477014480` for this intentionally unrelated test repository.

These results make `sigstore-verify` 0.18.0 a promising candidate and resolve the transparency-verification gaps
observed in `sigstore` 0.15.1 for this tested case. They do not constitute production approval.

### Linux and Windows runner validation

On 6 December 2026, [validation run 47656934488](https://github.com/NovaVoidHowl/ChillMelon/actions/runs/47656934488)
passed on GitHub-hosted Ubuntu and Windows x64 runners for commit `9618324`. The
[isolated tests](https://github.com/NovaVoidHowl/ChillMelon/tree/9618324cc75b68d18a38be9392b5fdc11652fd86/tests/sigstore-validation)
on the validation branch verified the public `cli/cli` attestation against a
pinned digest and embedded public-good trust root, including identity and transparency checks and tampering cases.
Separate live checks downloaded and verified the actual release asset, rejected altered bytes, fetched current TUF
metadata into a temporary cache, reloaded it offline and rejected expired metadata. An empty offline cache was
also rejected. A [subsequent run](https://github.com/NovaVoidHowl/ChillMelon/actions/runs/47658058110) also passed
on both runners after updating the checkout action.

The runner's artifact verification used the embedded root; its TUF cache checks did not verify that artifact using
the fetched root. These tests do not establish secure production cache handling, ChillMelon's release workflow and
policy, API and bundle-download redirect handling, or independent AWS approval. Keep self-updates gated until the
remaining acceptance criteria are demonstrated.

## Alternatives considered

- Invoke `gh attestation verify` at runtime: GitHub supports it, but it introduces a separate runtime executable and
  complicates the standalone distribution model.
- Trust the GitHub owner/repository name alone: simpler, but does not detect repository renames or name reuse.
- Trust a checksum without an attestation: checks byte equality but does not establish build provenance.
- Select `sigstore` 0.15.1: its tested bundle verifier did not fully validate the required transparency evidence.

## Consequences

- The crate choice remains conditional on the prototype; an Apache-2.0 licence does not remove the need to assess
  maintenance status, API stability, dependency footprint and supported platforms.
- Pin the repository ID and expected identity policy in the updater, and document the process for any intentional
  move to a new source repository or release workflow.
- GitHub API and Sigstore trust-root availability may affect online update checks. Offline use must follow the
  previously accepted approval-cache limit and the verifier's own TUF trust-metadata expiry rules; never treat
  expired or invalid trust metadata as valid.
- Test certificates and bundles from a real public release without making tests depend on live services. Avoid storing
  temporary bundle URLs, credentials or other bearer-like query strings in fixtures or logs.

## References

- [GitHub: Using artifact attestations to establish provenance for builds](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations)
- [GitHub: Artifact attestations](https://docs.github.com/en/actions/concepts/security/artifact-attestations)
- [GitHub REST API: Repository attestations](https://docs.github.com/en/rest/repos/attestations)
- [GitHub CLI: `gh attestation verify`](https://cli.github.com/manual/gh_attestation_verify)
- [`sigstore` crate documentation](https://docs.rs/sigstore/latest/sigstore/)
- [`sigstore` 0.15.1 bundle verifier source](https://docs.rs/sigstore/0.15.1/src/sigstore/bundle/verify/verifier.rs.html)
- [`sigstore` 0.15.1 GitHub attestation fixture](https://docs.rs/crate/sigstore/0.15.1/source/tests/data/bundle_v03.json)
- [`sigstore-verify` 0.18.0 documentation](https://docs.rs/sigstore-verify/0.18.0/sigstore_verify/)
- [`sigstore-trust-root` 0.18.0 documentation](https://docs.rs/sigstore-trust-root/0.18.0/sigstore_trust_root/)
- [ChillMelon repository metadata](https://api.github.com/repos/NovaVoidHowl/ChillMelon)
