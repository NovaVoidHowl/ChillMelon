# 0025: Local history and force resync

- Status: Accepted
- Date: 2027-01-01

## Context

A sound database can be an old copy. A generation ID alone misses lost steps within that generation.
This extends [ADR 0022](0022-operation-storage-and-recovery-coordination.md) and settles the history model in
[ADR 0023](0023-sqlite-durability-and-interrupted-transaction-recovery.md).

## Decision

Keep a protected local SQLite database and a separate protected local history witness. The witness tracks
which store and progress to expect. Check both on restart and before relying on history. Check outstanding
intents against backups and actual files. Missing, inconsistent or uncertain evidence blocks changes to every
possibly affected installation, all if scope is unknown. Preserve the evidence even if SQLite cannot save a block.

Default to [guided recovery](0029-recovery-and-external-edits.md). If history cannot be reconciled, discourage
**force resync** and expose it only as an advanced last resort:

1. Preserve the original evidence. Warn that past work may be lost and history cannot be proved.
2. Inspect the current installation under [resource locks](0027-resource-locks.md). Preview the proposed
  database changes and unresolved paths. Require explicit confirmation and revalidate the preview.
3. Rebuild the database from verified current observations only. Establish a new local baseline. Never edit
  game files, invent past steps, infer approval or revive old plans. Verify and durably record the outcome.
  Leave any unresolved scope blocked. A warning, empty replacement or matching pair alone clears nothing.

## Alternatives considered

A TPM would tie recovery to hardware. A hosted witness adds cost, outages and a dependency on an operator.
Local evidence keeps recovery offline and under the user's control.

## Consequences

Restoring a matching older pair can be undetectable. We accept this risk. Agreement proves neither freshness
nor delivery of a reply. See the [disk replay study](../operation-store-qualification.md#protected-history-and-disk-replay).
Witness encoding, crash ordering, enrolment, protection during rebuild and proof for each unblock still need
design and fault tests. The [test writer](../guarded-operation-writer.md) grants no live authority.
