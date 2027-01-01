# 0021: Configuration and operation storage

- Status: Accepted
- Date: 2026-12-06
- Extended by [ADR 0025](0025-local-history.md) for the witness and [ADR 0027](0027-resource-locks.md)
  for locking. The installation archive below is distinct from [game-file backups](0028-backup-archives.md).

## Context

The GUI, CLI and local service share configuration and must coordinate operations across processes. Users need to
understand and repair their settings, including when a newer or malformed configuration cannot be read. Durable
operation and recovery records must satisfy [ADR 0009](0009-backup-and-recovery.md), while shared plans and
single-use application remain subject to [ADR 0015](0015-local-service-api-contract.md),
[ADR 0016](0016-local-service-api-details.md) and [ADR 0017](0017-command-line-interface.md).

## Decision

Use a versioned, human-readable YAML file for user configuration and SQLite for shared operation and recovery
records. The stores have different purposes: YAML is authoritative for installation settings, while operation records
refer to stable installation IDs rather than duplicating configuration as an alternative source of truth.

Store application data in `.chillmelon` directly under the user's home directory on Linux and Windows. Mark the
directory hidden on Windows; this attribute is not an access control. Use appropriate access controls for sensitive
data as required by the existing ADRs.

Users choose which installations to add. Each has a stable, unique UUID, a user-editable display name and a path.
Trim leading and trailing whitespace from names and require them to be unique using full Unicode case folding. Retain
the chosen display casing. Do not silently reuse an ID or retarget plans to a different installation. The GUI may
remember a selected installation; CLI commands must continue to specify their target as required by ADR 0017.
Revalidate a saved path before use as required by [ADR 0003](0003-steam-and-game-detection.md).

If configuration is absent, indicate that setup is needed and create it only when the user explicitly starts setup.
Report malformed files, unsupported versions and unrecognised fields with useful details; leave the original file
untouched so the user can repair it. Users should close ChillMelon before editing configuration manually.
Preserve hand-written comments and formatting where possible when saving; if an edit cannot be made safely, report
the problem instead of silently discarding user content.

Coordinate cooperating YAML readers and writers using an OS-backed lock on a stable separate lock file, and replace
the YAML atomically when saving. The existence of a lock file alone does not establish that an operation is active.
Use SQLite transactions for shared state; SQLite permits concurrent readers but serialises writers. A persisted
in-progress record alone is not proof that its process is still alive.

Removing an installation must offer a choice to archive its information or discard it. An archive is a
`.chillmelon-bu` ZIP saved to a user-chosen location and includes installation settings, relevant records, mod files,
existing mod backups and user-selected mod settings. Users can select sections of `UserData/MelonPreferences.cfg`
and additional files within the game directory, regardless of filename. A missing mod configuration is not invented;
inform the user that the mod may need configuring.

Support restoring an archive to a different installation with user-selected conflict resolution, including granular
text comparison and interactive merging where feasible. Imported old recovery records are legacy information only,
not replayable operations. Any removal of game files from the original installation requires a separate reviewed
approval and must preserve incomplete recovery data and avoid guessing ownership, consistent with ADRs
[0009](0009-backup-and-recovery.md) and [0010](0010-removal.md).

## Evaluation

A standalone prototype ran on GitHub-hosted Linux and Windows runners:
[validation run](https://github.com/NovaVoidHowl/ChillMelon/actions/runs/47674417228). Eight independent writers
completed 400 total read-modify-write updates without loss, with readers also running. A SQLite reader completed while
an uncommitted write was held, while a cooperating YAML reader waited. After terminating a writer before its
commit or replacement, the old state remained and a further update succeeded.

These are limited correctness checks, not benchmarks or proof of power-loss durability, network filesystem support,
all crash points, real configuration handling or production recovery. They do not select a production crate.

## Alternatives considered

- YAML only: easy to inspect, but safe transactional operation and recovery state requires more application machinery.
- SQLite only: provides transactions, but is not readily editable by users.
- In-memory coordination: loses state on restart and cannot coordinate independent processes.

## Consequences

- [ADR 0022](0022-operation-storage-and-recovery-coordination.md) defines missing-database handling, operation liveness
  and coordination requirements for cross-store changes.
- Specify and test cross-store ordering, reconciliation and crash recovery before implementing operations that change
  both stores. Neither atomic YAML replacement nor SQLite transactions provide an atomic transaction across both.
- Protect YAML updates from conflicting cooperating processes and report failures. External editors do not necessarily
  honour locks; avoid silent overwrites and do not claim locks protect against arbitrary manual edits.
- Configuration storage currently does not verify that its directory and YAML are protected against replacement by
  another local user. Such an account can alter saved settings or installation paths; an advisory lock does not prevent
  this. Define and test appropriate Linux and Windows ownership, access-control and replacement protections before
  enabling operations that change game files.
- Design database schemas, migrations, permissions, lock timeouts, operation liveness and recovery before use. Validate
  crash points and durable writes, including Windows and power-loss considerations.
- Define detailed archive formats, conflict handling for binary files and legacy records, path safety and removal
  safeguards before implementing archive or restore. Never replay imported legacy records.
- Unicode case folding is locale-independent; Unicode data upgrades may affect comparisons and must be considered when
  validating existing names.
