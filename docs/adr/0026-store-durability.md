# 0026: Operation store durability

- Status: Accepted
- Date: 2027-01-01

## Context

A successful commit does not establish persistence of every directory entry. This settles the clean writer
baseline and target profiles from [ADR 0023](0023-sqlite-durability-and-interrupted-transaction-recovery.md).
Its remaining proposals, including any future recovery of an original database, stay open.

## Decision

Use SQLite `journal_mode=DELETE` and `synchronous=EXTRA`. Check both on each clean writer. Refuse fallback.
Use only qualified, protected local stores for the [database and witness](0025-local-history.md).

| Full support target | Required approach | Evidence still needed |
| --- | --- | --- |
| Linux ext4 and Btrfs | Sync files and parent directories. Check errors. | Qualify each profile, including rename, unlink and restart. |
| Windows NTFS | Report file flushes as file-only. | Investigate stronger guarantees for names, journal deletion and other metadata. |

After unexpected shutdown recheck both records, sidecars and unfinished effects before allowing changes.
Preserve unexpected evidence. Never open the original for automatic replay. Where a required durability
boundary cannot be established, block the operation. We give no physical power-loss guarantee.

FAT32 and exFAT are candidates for restricted game storage only after testing. They cannot host the protected
store. Check each role independently, including [backup capacity and file limits](0028-backup-archives.md).

## Alternatives considered

The exclusive store lock limits WAL's concurrency benefit. WAL adds checkpoints and sidecars. PERSIST and
TRUNCATE leave journals that complicate inspection. DELETE simplifies refusal of unexpected remnants.
EXTRA requests added protection on deletion where supported, at the cost of extra I/O.

## Consequences

No target is production-qualified by this decision. Keep sensitive writes and game changes disabled.
[Qualification](../operation-store-qualification.md) must cover detection, permissions, flush failures and
abrupt interruption per profile. Neither a process kill nor a VM reset proves device durability.
