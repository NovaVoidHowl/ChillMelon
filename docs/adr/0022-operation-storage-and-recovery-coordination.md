# 0022: Operation storage and recovery coordination

- Status: Accepted
- Date: 2026-12-06
- Extended by [local history](0025-local-history.md), [durability](0026-store-durability.md),
  [resource locking](0027-resource-locks.md) and [reviewed recovery](0029-recovery-and-external-edits.md).
  Initialisation and warning consent alone still cannot authorise work.

## Context

[ADR 0021](0021-configuration-and-operation-storage.md) selects SQLite for operation and recovery records and YAML
for configuration. [ADR 0009](0009-backup-and-recovery.md) requires durable recovery data before game files change.
[ADR 0015](0015-local-service-api-contract.md) requires shared, single-use plans and retained operation results.
Neither a SQLite transaction nor a YAML file replacement can atomically commit changes to both stores and game files.

## Decision

### Database lifecycle

Put the SQLite database in the existing per-user `.chillmelon` directory. Missing databases are not silently recreated:
explicit setup or recovery is required. Before creating an empty replacement, warn that existing operation and
recovery history may have been lost. Acknowledging that warning does not make an affected installation safe to
change; unresolved recovery must still block changes under ADR 0009.

Version and identify the database independently from the YAML file. Reject corrupt, unrecognised or newer databases
without overwriting them. Create new databases without replacing existing files. Define and test each migration before
applying it; preserve recovery information and report failures. Database initialisation alone does not authorise game
changes or establish that a previous database was not lost.

Before storing sensitive paths or records, establish and verify appropriate permissions or access controls for the
database, its directory and SQLite sidecars on each platform. A hidden directory is not sufficient access control.
Do not silently proceed if the required protection cannot be established.

As an initial Linux safeguard, empty-database setup requires the application directory itself to be a real directory
owned by the effective user with mode `0700`. Refuse unsafe existing directories rather than silently changing their
permissions. Linux validation checks the database and existing sidecars for restricted permissions, ownership and
links. Initialisation refuses existing SQLite sidecars on either platform, preserving them for review. These
checks alone are not sufficient to permit sensitive records.

On Windows, setup and validation require a protected directory DACL granting access only to the effective user,
SYSTEM and Administrators, including inheritable full control for the user. Database and existing sidecar checks
also require trusted ownership, restricted DACLs, ordinary files and no additional hard links. Unsupported ACL
entries are rejected conservatively. A separate confirmation-bearing API can replace the existing directory DACL;
the caller must warn that inherited permissions on existing children may change, and that failures may leave partial
changes. Existing files are checked separately because inheritance propagation is not guaranteed. Windows CI has
exercised these checks. A separate-user effective-access experiment passed on a GitHub-hosted Windows runner,
including positive controls and checks of the database and live SQLite sidecars. A local security review found no
vulnerabilities but identified reparse-point, path-replacement and impersonation test gaps; added tests for those
cases passed in subsequent Windows CI.

If existing directory permissions need tightening, explain the impact on existing files and require explicit user
consent before changing them. If consent is not given or access controls cannot be established and verified, stop and
report the problem; do not silently modify permissions.

Protect storage paths against replacement by other unprivileged users; do not claim protection against malicious
processes running as the same user or against privileged administrators. On Linux, inspect each existing path component
through directory-relative no-follow handles and require trusted ownership and parent permissions that prevent
replacement. Sticky writable ancestors are acceptable only when their next existing component has a trusted owner.
On Windows, hold directory handles that deny delete sharing through database access and reject reparse points. These
guards do not protect future unimplemented workflows.

The empty-database bootstrap uses a private guarded SQLite connection. Before opening it for writing, check existing
sidecars and refuse them rather than allowing automatic recovery. Keep the Windows directory and database handles
until SQLite has closed, and set and verify SQLite's `temp_store=MEMORY`. The bootstrap checks its live sidecars before
committing. SQLite's bundled Unix VFS derives journal, WAL and shared-memory permissions from the database, while its
Windows VFS relies on the protected directory's inherited ACLs. Tests exercise live rollback journals and WAL sidecars;
the guarded-connection tests passed in Windows CI.

Initialisation, validation and the writable-open check coordinate using an exclusive OS-backed `operations.lock`,
held until SQLite connections close. Validate the lock's privacy and reject links; keep it in the protected application
directory and do not delete it after use. Acquisition waits up to ten seconds before reporting a timeout. This
serialises database access between cooperating ChillMelon processes, not external SQLite clients; stop those clients
before accessing the store. A lock is not evidence that recovery is unnecessary.

For an existing database, refuse any existing journal, WAL or shared-memory sidecar before opening SQLite, preserving
it for review. Also refuse WAL-mode databases even when no sidecar is present, because reading them can create
sidecars. For rollback-journal databases, check the header, validate identity, schema version and integrity using a
read-only connection, check again for sidecars and then open a guarded writable connection while retaining the lock.
Confirm SQLite did not fall back to read-only access. The public writable check closes that connection and releases the
lock before returning; its result cannot authorise a later write.

This is not a general write or recovery API. Future writes require restricted SQL and settings, coordination with
external clients or an explicit exclusion policy, explicit recovery handling, and durability and crash-recovery tests.
The temporary-store setting alone does not secure every SQLite file or arbitrary SQL. Do not enable sensitive
operation or recovery records until the complete lifecycle is designed and verified. The new writable-open and lock
tests passed in Windows CI. An extension of the separate-user experiment to check access to the lock file still
requires Windows CI.

### Plans, operations and liveness

Store immutable approved-plan contents and their target installation UUID. Revalidate the installation, path, plan
contents, game state and affected resources before applying the plan. Retain the single-use guarantee after normal
result cleanup; a missing or expired plan must never become permission to apply it again. Preserve interrupted and
recovery-required records independently of ordinary result retention.

Atomically record plan consumption and the associated operation in a SQLite transaction. A repeated request returns
the retained operation or rejects the request after its result is removed, as required by ADR 0015. Store operation
state, progress, outcomes and rollback details as required by ADR 0016; unknown states fail closed.

Coordinate each file-changing operation with OS-backed locks held for its lifetime, not a process ID or the existence
of a lock file. Acquire an installation lock before recording an active operation and retain it until its final state
is durable. A process inspecting an active record must not declare it interrupted while its installation lock is held.
Once the lock can be acquired, an unfinished record must be inspected as potentially interrupted; never silently
re-execute it. Recovery is offered to the user as required by ADR 0009.

Allow parallel operations on different installations only when their affected game paths, backup locations and other
shared resources can be shown not to conflict. If disjointness cannot be established, stop and report the conflict.
Acquire multiple resource locks in a deterministic order, and do not hold a SQLite write transaction while waiting
for another lock.

### Crash ordering and cross-store changes

Before the first game-file change, durably record recovery information and preserve the affected prior contents.
Record progress at the points needed to distinguish completed work from work that may need recovery. A process crash
at any point must not turn an incomplete operation into success or trigger automatic replay.

For changes spanning YAML and SQLite, take the relevant resource lock and coordinate the YAML lock before the SQLite
transaction. Persist an intent and sufficient prior state before changing either store, then record completion.
If interrupted, reconcile the recorded phase and actual state conservatively; surface ambiguity and require user
review rather than guessing, retargeting an installation ID or discarding recovery data. Define and test the exact
ordering for each cross-store workflow before enabling it.

External editors need not honour ChillMelon's locks. Users should close ChillMelon before editing YAML manually;
revalidate before changes and do not claim that a file check can eliminate all external-edit races.

### Archives and restored records

Take a consistent SQLite snapshot when exporting records; do not copy only the main database file while a WAL may
contain committed data. Imported recovery records are legacy information only, never executable work, as required
by ADR 0021. Define and validate the archive format and handling of incomplete recovery before implementation.

## Alternatives considered

- Automatically recreate a missing database: convenient, but could silently erase evidence of interrupted work.
- Use only SQLite status or process IDs for liveness: process IDs can be reused and persisted records outlive processes.
- Serialise every installation globally: simpler, but prevents safe independent operations.
- Treat YAML and SQLite writes as one atomic transaction: neither storage mechanism provides that guarantee.

## Consequences

- Implement schema constraints, permissions, lock ordering, retry safety and lifecycle transitions before enabling
  file-changing operations. A database bootstrap is not an operation or recovery implementation.
- Test concurrent processes, retry races, lock-holder termination, interrupted stages, overlapping paths, missing
  and incompatible databases, failed writes and permission failures on Linux and Windows.
- Verify durability and recovery under real crash and power-loss conditions; passing process-kill tests alone is not
  sufficient. SQLite WAL and filesystem semantics must be validated for each supported storage environment.
