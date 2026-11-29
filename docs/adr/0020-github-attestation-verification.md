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

The Rust `sigstore` crate supports Sigstore bundle verification, digest matching, certificate policies and a
Sigstore public-good trust root backed by TUF. However, the crate describes itself as experimental. Its suitability
for verifying GitHub-generated artifact attestations must be demonstrated before production use.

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

Evaluate the `sigstore` crate as a candidate verifier, with only the required verification and trust-root features
enabled. Its current documented policies cover the OIDC issuer and GitHub workflow name, repository, ref and
trigger. The prototype must demonstrate a safe check of the signed numeric repository identifier as well; do not
silently replace that requirement with a repository-name check.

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
a test-suite dependency. If the crate or another in-process Rust implementation cannot satisfy the policy reliably,
keep automatic updates disabled until a suitable verifier is selected. Manual installation remains available.

## Alternatives considered

- Invoke `gh attestation verify` at runtime: GitHub supports it, but it introduces a separate runtime executable and
  complicates the standalone distribution model.
- Trust the GitHub owner/repository name alone: simpler, but does not detect repository renames or name reuse.
- Trust a checksum without an attestation: checks byte equality but does not establish build provenance.
- Select `sigstore` immediately: its API appears to cover the required primitives, but the crate is explicitly
  experimental and signed repository-ID enforcement has not yet been proven.

## Consequences

- The crate choice remains conditional on the prototype; its Apache-2.0 licence does not remove the need to assess its
  experimental status, API stability, dependency footprint and supported platforms.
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
- [ChillMelon repository metadata](https://api.github.com/repos/NovaVoidHowl/ChillMelon)
