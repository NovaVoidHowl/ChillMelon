# 0009: Backup and recovery

- Status: Accepted
- Date: 2026-11-29
- Partly superseded on 2027-01-01 by [ADR 0029](0029-recovery-and-external-edits.md) for restart review
  and [ADR 0030](0030-retention.md) for retention. [ADR 0028](0028-backup-archives.md) defines the archive.

## Context

Installing, updating or moving mods and MelonLoader can change files in an existing game installation. An error,
interruption or unexpected external change must not silently destroy the user's files. [ADR 0008](0008-installation.md)
requires installation plans and preservation of existing mods on failure.

## Decision

Before applying a plan, preserve the existing files that the plan would change or remove. Record enough information to
identify the game installation, operation, original paths and prior file contents, and to distinguish newly created
files from files that existed beforehand. Backups cover affected files, not a complete copy of the game.

By default, keep backups in a dedicated folder alongside the game files. For each installation, let the user instead
choose ChillMelon's application data directory or a custom folder. Validate the selected location and report
permissions, space and other failures before changing game files. Never silently fall back to a different location.

The original default was five successful-plan backups per installation. [ADR 0030](0030-retention.md) changes
this to three and distinguishes disposable fragments from unresolved evidence. Surface cleanup failures and
preserve backups when their safety or ownership is uncertain.

Treat an approved multi-item plan as a single recovery unit. If any item fails, stop applying the plan and attempt to
roll back every change already made by that plan, including successfully completed items. Report the failure and whether
rollback succeeded; never report success if either the plan or rollback failed.

Keep a durable operation record and recovery data before making changes, updating the record as work progresses. On
restart, detect interrupted operations, explain their state and offer recovery before allowing further changes to the
affected installation. [ADR 0029](0029-recovery-and-external-edits.md) requires guided review after interruption.
Preserve the recovery data and never replay automatically.

Allow users to review and restore retained backups for the relevant installation. Preview affected paths and obtain
approval before restoration. Detect conflicts or files changed since the backup; do not silently overwrite unrelated or
newer user changes. The game must be closed for recovery or restoration.

## Alternatives considered

- Back up the entire game: simpler to describe but consumes unnecessary storage and may include unrelated user data.
- Recover only the failed item and leave earlier items applied: simpler, but leaves a partially applied plan.
- Keep backups only until an operation succeeds: saves space, but offers no recovery after a later problem is noticed.

## Consequences

- [ADR 0021](0021-configuration-and-operation-storage.md) selects SQLite for operation and recovery records and
  introduces user-selected installation archives. It does not relax these recovery safeguards.
- Implement staging and durable operation records so an interruption at any step is recoverable. Backup storage may be
  on another filesystem, so cross-filesystem moves must not be assumed atomic.
- Test isolated fixtures for partial downloads, failed writes, interruptions at each operation stage, rollback and
  restore failures, external changes, conflicting destinations, unavailable backup locations and retention limits.
- Validate backup paths and metadata before use. Backups and recovery must not overwrite unrelated files or follow
  unsafe links outside intended directories.
- The mechanics and scope of mod and MelonLoader removal remain a separate decision; removal must use compatible
  backup and recovery safeguards.
