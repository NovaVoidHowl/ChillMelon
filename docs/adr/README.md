# Architecture decision records

Store significant architecture decisions in this directory. Each record should describe the context, alternatives,
decision, reasoning and consequences, as well as its status.

When a decision changes, add a new record and link it to the record it supersedes; retain the earlier record for history.

## Game-file safety

Read the accepted policies below alongside the earlier records. Acceptance sets the design only.
Sensitive operation records and live game-file changes remain disabled.

| Policy | Earlier records |
| --- | --- |
| [0025 Local history and resync](0025-local-history.md) | [0021](0021-configuration-and-operation-storage.md), [0022](0022-operation-storage-and-recovery-coordination.md) |
| [0026 Store durability](0026-store-durability.md) | [0023](0023-sqlite-durability-and-interrupted-transaction-recovery.md), still proposed in other respects |
| [0027 Resource locks](0027-resource-locks.md) | [0022](0022-operation-storage-and-recovery-coordination.md) |
| [0028 Backup archives and space](0028-backup-archives.md) | [0009](0009-backup-and-recovery.md), [0021](0021-configuration-and-operation-storage.md) |
| [0029 Recovery and external edits](0029-recovery-and-external-edits.md) | [0009](0009-backup-and-recovery.md), [0024](0024-shared-catalogue-cache.md) |
| [0030 Backup and log retention](0030-retention.md) | [0009](0009-backup-and-recovery.md), [0015](0015-local-service-api-contract.md) |
