# 0030: Backup and operation log retention

- Status: Accepted
- Date: 2027-01-01

## Context

Users need recent restore points and diagnostics without losing evidence during cleanup. This supersedes the
five-backup default in [ADR 0009](0009-backup-and-recovery.md).

## Decision

Keep the latest three successful-plan backups per installation and the last three operation logs by default.
Make both counts configurable. Allow indefinite pinning. Show storage usage without imposing a storage cap.
Warn on low space and block work that would breach the [reserve](0028-backup-archives.md).

Immediately exclude failed or incomplete backup artefacts from restore and delete them as soon as safely
identified as owned, disposable and unnecessary for recovery. Preserve uncertain evidence separately.
Report cleanup failures. A verified backup of a failed operation is valid evidence. Keep it pinned through
resolution. Never mistake a failed operation for a failed backup.

Pruning logs must preserve unresolved evidence, incomplete records and single-use protection. Logs are distinct
from completed API results under [ADR 0015](0015-local-service-api-contract.md). Its configurable 30-day
result default remains unchanged.

## Alternatives considered

A byte cap makes the number of restore points unpredictable. Age-only cleanup can erase evidence during
long repairs. Keeping all failed fragments wastes space and may present unusable restore points.

## Consequences

Pinned data may grow without bound. [Cleanup](../backup-and-recovery.md) needs guarded ownership checks,
durable deletion intent, interruption tests and a way to distinguish disposable fragments from evidence.
The disposition of verified failed-plan backups after resolution still needs design.
