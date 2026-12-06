# 0018: Standalone updates

- Status: Accepted
- Date: 2026-11-29

## Context

[ADR 0013](0013-distribution-and-updates.md) calls for self-update of standalone distributions while leaving
package-managed installations under their package manager's control. Updates must be verified, approved and applied
without destroying working executables. The separately distributed GUI, CLI and service also share local state.

## Decision

### Checks and consent

During GUI onboarding, ask whether to enable automatic update checks. Do not enable them without opt-in, and let users
change the setting later. The CLI and service check only when explicitly requested. Use stable releases by default and
offer a separate opt-in pre-release channel. Checking contacts external services; explain this during onboarding.

An available update is a notification, not permission to change files. Ask separately before downloading an update
and before applying the staged update. Non-interactive workflows require explicit choices rather than implicit
approval. Continue to follow ADR 0013 for package-managed or uncertain installation types.

### Release verification and independent approval

Initially publish releases on GitHub and enable immutable releases. Generate GitHub build attestations for released
artifacts. Verify the attestation for the exact downloaded artifact, including the expected repository identity and
release workflow, before applying it. Immutable releases protect published assets and tags from modification, but do
not prevent deletion or make a compromised build trustworthy.

Maintain a separate, independently administered AWS HTTPS JSON endpoint listing manually approved releases and their
SHA-256 hashes. Approval must bind the version, channel, platform, architecture, component and exact artifact hash.
A maintainer reviews and approves each release independently; the GitHub publishing workflow must not be able to
approve its own hashes. Protect the AWS administration and approval permissions separately from GitHub. The endpoint
and approval-document model are defined in [ADR 0019](0019-update-approval-manifest.md).

The updater validates the endpoint's TLS certificate and hostname using normal HTTPS trust. It needs no embedded AWS
credentials and no separate AWS signing key. Require both a valid GitHub artifact attestation and a matching AWS
approval; neither a checksum alone nor mutable GitHub release labels are sufficient. Check the approval again before
applying. If the endpoint is unavailable, a previously verified approval may be used only within the 24-hour cache
limit in ADR 0019. Invalid, denied or unverifiable approvals fail closed and leave the existing installation unchanged.

The required attestation identity policy and Rust implementation gate are defined in
[ADR 0020](0020-github-attestation-verification.md). Protect release workflow changes and signing permissions;
attestations establish provenance, not proof that the source or build is safe. The two checks reduce the risk of a
single compromised publishing system, but do not protect an already compromised client or a malicious release
deliberately approved by a maintainer.

### Application and recovery

Offer updates to individual standalone components and coordinated updates of selected installed standalone
components. Check shared-state and data compatibility before either kind of update; block updates that would leave
installed components incompatible. Never replace package-managed components.

Stage verified downloads after approval and apply only after separate approval and after all affected components have
stopped safely. Ask users to stop other affected components rather than interrupting a running process or operation.
Coordinate with other processes so they cannot race the update. Do not overwrite running binaries unsafely.

Keep the previous binaries until successful installation is confirmed. Treat a coordinated update as one recovery
unit: on failure, attempt to restore every component changed by that update. Keep durable recovery information for
interruptions; report failures and whether recovery succeeded, and preserve the files needed for further recovery
when it did not. Do not report success merely because an update was staged or scheduled.

Do not silently downgrade during normal update checks or channel changes. Allow a separately requested and confirmed
downgrade with clear warnings and shared-data compatibility checks. A failed-update rollback is a separate recovery
case. Design replay and downgrade protection so a stale response cannot trigger an unintended downgrade.

## Alternatives considered

- Package-manager updates only: simpler, but does not support standalone installations.
- Automatic downloads and installation: convenient, but does not preserve the selected approval steps.
- GitHub release checksums alone: detect accidental corruption but do not independently authenticate a release.
- A separate AWS signing key for approvals: adds a signing and key-recovery system beyond the selected HTTPS endpoint.
- Updating each component without compatibility checks: risks making shared state unusable by other components.

## Consequences

- Design and test the independent AWS approval workflow and infrastructure, including permissions, MFA for human
  administration, endpoint availability, response freshness, revocation and release-channel handling. Runtime
  availability depends on AWS and GitHub; do not silently bypass either verification check.
- Complete the Rust verifier prototype, release-workflow identity, trusted-root handling and safe recovery if the
  trust configuration changes before enabling self-update.
- Define platform-specific staging, helper and restart mechanics, installation-type detection, process coordination,
  shared-data compatibility, downgrade safeguards and interruption recovery before implementation.
- Test checks and consent, both verification failures, revoked approvals, stale responses, mixed distribution types,
  running components, failed multi-component updates and recovery using isolated fixtures on Linux and Windows.
