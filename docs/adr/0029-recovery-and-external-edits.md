# 0029: Whole-plan recovery and external edits

- Status: Accepted
- Date: 2027-01-01

## Context

A crash and an external update can leave the same bytes. This replaces any implied automatic restart repair
in [ADR 0009](0009-backup-and-recovery.md) and extends [local history](0025-local-history.md).
A [catalogue match](0006-installed-mod-identification.md) for display alone cannot prove file contents.

## Decision

Pass or fail the whole plan. On known failure stop and roll back safe steps in reverse dependency order,
including earlier items. Report failure even after full rollback. Never replay automatically or overwrite blindly.

On interruption block the affected scope, all possible targets if unknown. Show confirmed and uncertain steps,
backup health and external differences. Ask whether edits were expected. Offer guided review:

- Keep expected changes and update records after checking the actual files.
- Preserve current state first, then restore from a verified backup with approval.
- Defer and leave the block in place.

[Reacquire locks](0027-resource-locks.md), revalidate and verify the resolution. Durably record it before
unblocking. For voluntary restore preview additions, replacements and deletions, obtain approval and make a
[verified backup](0028-backup-archives.md) of current state before applying the new plan with the game closed.

### Changes outside ChillMelon

Scan at startup and before changes. Warn when an external updater such as CVRModUpdater is detected. Do not
disable, control or compete with it. Record external origin without guessing the actor. Retain existing backups.
Use verified file hashes from a trusted catalogue. Neither filenames nor updater presence proves identity.

Offer bulk adoption of verified matches into records. Optional automatic acceptance is **off by default**.
Offer to register dependencies. Review moved, missing, ambiguous or unknown files separately. Never let
automatic acceptance resolve interrupted work or authorise game edits.

Offline, use a trusted [cached catalogue](0024-shared-catalogue-cache.md) for matching and mark it stale.
Recording observed files does not install, update or move them. Keep the restrictions on catalogue actions in
[ADR 0005](0005-mod-catalogue.md) and [ADR 0007](0007-mod-state.md).

## Alternatives considered

Blind rollback can destroy wanted edits. Ignoring drift can apply stale plans. Review preserves user choice
while verified bulk adoption avoids asking once for every known file.

## Consequences

Define catalogue hash provenance, conflict checks, recovery evidence and user flows before implementation.
The [recovery design](../backup-and-recovery.md) does not enable live writes. The future
[ChilloutVR plugin](https://github.com/NovaVoidHowl/ChillMelon/issues/52) is out of scope.
