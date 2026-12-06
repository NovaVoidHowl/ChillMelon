# 0019: Standalone update approval manifest

- Status: Accepted
- Date: 2026-11-29

## Context

[ADR 0018](0018-standalone-updates.md) requires an independent AWS approval of each standalone update artifact,
alongside verification of its GitHub build attestation. Update checks are read-only and low volume; the service must
be separate from the GitHub release workflow so that compromising the release path alone cannot approve its own
artifacts.

## Decision

Serve a public, read-only JSON approval manifest over HTTPS using Amazon S3 and CloudFront. Do not use an S3 website
endpoint, which does not support HTTPS. Keep the S3 bucket private and allow CloudFront to read it; the client needs
no AWS credentials. Use the normal system TLS certificate and hostname validation. No API Gateway, Lambda, AWS
signing key or embedded AWS credential is required.

Use two document levels:

- `/versions.json` is the mutable index. It contains a schema version, monotonically increasing revision, approved
  version and channel identifiers, references to their version-info documents, and explicit revocations.
- `/version-info/{version}.json` contains immutable approval details for one release, including its GitHub repository
  and tag, expected build-workflow identity, and the SHA-256 hash for each component, platform and architecture
  artifact.

Publish each version-info document before updating the index to reference it. Never overwrite a published
version-info document. If an approval record is wrong, revoke it and publish a corrected application release under a
new version identifier. The index supports both whole-version revocation and revocation of a specific artifact,
identified by its version, component, platform, architecture and hash. A revocation overrides any approval.

Manage the S3 bucket, CloudFront distribution, access policy and approval documents with OpenTofu. Keep the approval
configuration and AWS publishing authority separate from the ChillMelon source and GitHub release workflow. A
maintainer must review the proposed OpenTofu changes and manually apply them using an AWS role protected with MFA.
The GitHub release workflow must have no permission to update the approval documents or assume that role.

Set a short CloudFront cache lifetime for `/versions.json`, defaulting to five minutes. Version-info documents are
immutable and may use a longer cache lifetime. On each update check and immediately before applying an update, fetch
the current index when online, then verify the referenced version-info document and exact artifact hash. Persist the
highest accepted index revision and reject a lower revision rather than silently accepting a replayed index.

If the approval endpoint is unavailable, allow use of a previously fetched and verified approval only while its
locally cached index is no more than 24 hours old. Do not allow a first-time approval lookup to succeed offline.
When an online response is available, a revocation or denial takes precedence over any cached approval. Do not fall
back to cached approval for malformed, invalid or explicitly denied responses. If there is no usable current or
cached approval, do not install the update.

## Alternatives considered

- One complete manifest: simpler to fetch, but requires republishing all release records for each change.
- API Gateway mock response: possible for small responses, but release updates would redeploy API configuration and
  AWS documents mock responses as unsuitable for large templates.
- API Gateway, Lambda and S3: more flexible for dynamic queries, but adds runtime code and services for a static
  allowlist.
- A separate AWS signing key: adds key lifecycle and recovery work beyond HTTPS validation and independent access
  control.
- Removing revoked records: loses explicit revocation history and makes the reason for withdrawal less clear.

## Consequences

- Define the exact JSON schemas, endpoint URL, version syntax, index-revision persistence, HTTP cache headers and
  CloudFront/S3 deployment details before implementation. Define how approval history and revocation reasons are
  retained.
- Protect the OpenTofu state and AWS administrative role. MFA for human administration is not a substitute for
  restricting API credentials, state access or other principals that can change the manifest.
- A valid HTTPS response is trusted as the AWS approval; it is not independently signed. A compromised AWS account,
  trusted TLS authority or authorised approver could approve a malicious artifact. GitHub provenance and the AWS
  approval are separate checks, not a guarantee that a build is safe.
- A cached approval can remain usable for up to 24 hours after revocation while a client is offline. The five-minute
  CloudFront index cache can add a small delay before a connected client sees a change.
- Test ordering of new document and index publication, invalid and revoked artifacts, stale and regressed revisions,
  offline cache age, endpoint errors and CloudFront cache behaviour with fixtures or a controlled test environment.
