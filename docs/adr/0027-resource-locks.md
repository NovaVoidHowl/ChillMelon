# 0027: Installation and physical resource locks

- Status: Accepted
- Date: 2027-01-01

## Context

Two installation IDs can reach the same files. SQLite serialises database writes but cannot reserve those files.
This adopts the [resource protocol](../resource-identity-and-locking.md) under
[ADR 0022](0022-operation-storage-and-recovery-coordination.md) with [guided recovery](0029-recovery-and-external-edits.md).

## Decision

Share one protocol across GUI, CLI and service. Lock each installation and every overlapping physical resource,
including name slots, staging and rollback paths. Independent games may proceed in parallel. Serialise use of a
shared backup root. Refuse unknown overlap. In fixed order take installation UUIDs, physical keys, configuration
then short store locks. Never wait for another lock inside a transaction. Allow ten seconds for contention as
specified in the protocol. Never steal a lock.

Hold installation and resource guards from admission through durable completion or rollback. Require a closed
game. Revalidate external changes, identities and approval immediately before effects. Stop on drift. After
interruption block overlapping work until verified resolution is durable. Block all potentially affected work
if scope is uncertain. Release before user review, then reacquire and recheck.

## Alternatives considered

A global lock stalls unrelated games. Locking only by UUID misses aliases. Time-based takeover can misclassify
a slow live process as dead.

## Consequences

Locks coordinate cooperating processes only. The [identity fixture](../../crates/chillmelon-core/tests/resource_identity.rs)
checks static examples. Native alias handling, lock key compatibility, cross-process exclusion, conditional
writes and crash boundaries still need implementation and evidence.
