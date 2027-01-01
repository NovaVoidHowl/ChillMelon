# 0028: Game-file backup archives and space

- Status: Accepted
- Date: 2027-01-01

## Context

[ADR 0009](0009-backup-and-recovery.md) protects affected files across an entire plan. A backup may live on
a different volume. The installation export in [ADR 0021](0021-configuration-and-operation-storage.md) serves
a different purpose and does not define this format.

## Decision

Use ZIP with a custom extension still to be named. Preserve relative paths, contents, Linux executable flags
and Windows read-only flags. Use safe permission defaults. Do not preserve timestamps. Record absence so that
restore can preview deletions. Verify each file with SHA-512 when backing up and restoring. Reopen and verify
the completed archive against protected evidence before changing any game file. Reject unsafe paths and links.

Accept writable destinations that pass safety, publication, read-back, verification and file size checks.
Export copies anywhere the user can write. An export alone cannot authorise recovery.

For **each volume**, find the peak additional bytes simultaneously needed. Include archive and filesystem
overhead, staging, replacements, rollback, database and journal growth. Give no credit for compression or future
deletions. Require free space of at least the peak plus the larger of 64 MiB and 10% of that peak, rounded up.
For a 200 MiB peak require 264 MiB. For a 1,000 MiB peak require 1,100 MiB. Recheck before each phase.
Warn on low space and block if the reserve would be breached or capacity is unknown.

## Alternatives considered

Loose payloads require coordinating many published names. ZIP groups the inventory and bytes for transport.
A single global space check can hide a full target volume. Compressed size is unknown before writing.

## Consequences

The [SHA-256 examples](../../tests/backup-manifest.md) test an earlier proposal only. The
[format design](../backup-format.md) still needs encoding, limits, ZIP feature choices, guarded publication
and malformed archive tests. A digest alone proves neither origin nor ownership. Apply
[retention](0030-retention.md) only after classifying the archive and its recovery role.
