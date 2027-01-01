# Game-file backups and interrupted operations

[Installation](adr/0008-installation.md) and [backup policy](adr/0009-backup-and-recovery.md) define the whole
plan as the unit of recovery. See the [accepted safety decisions](adr/README.md#game-file-safety) for current
policy. The proposed steps below describe how to meet it.

## What exists today

The [operation store](../crates/chillmelon-core/src/operation_store.rs) creates a confirmed version 1 database
with only storage identity. It synchronises a staged file before publication. Validation and writable checks
refuse existing SQLite sidecars and WAL headers. The exclusive `operations.lock` covers access through close.
A successful check releases its guards and grants no later write. There is no plan ledger, installation lock,
backup engine or restart coordinator. [Store tests](../crates/chillmelon-core/tests/operation_store.rs) exercise
storage behaviour. Recovery on disposable copies cannot establish safe recovery of an original database.

The [guarded writer](guarded-operation-writer.md) and [recovery tests](guarded-operation-recovery.md) use
synthetic records. They do not authorise live writes. [ADR 0026](adr/0026-store-durability.md) selects DELETE
with EXTRA. Client exclusion, crash ordering and platform qualification still need evidence. Keep external
SQLite clients closed and unexpected sidecars intact. Never open an original database for automatic replay.

## Detect external changes

Follow [ADR 0029](adr/0029-recovery-and-external-edits.md) at startup and before changes. Warn about detected
updaters without interfering. Check trusted catalogue hashes, including trusted cached data offline, before
offering bulk adoption. Default automatic acceptance to off. Review moved, missing or unknown files separately.
Offer dependency registration, keep backups and record external origin without attributing the change.
Offline matching grants no permission to install or update.

## Decide what to preserve

Show the installation UUID, validated root, versions, dependencies, loader choice and exact changes for approval.
Require fresh catalogue data for catalogue changes. Download and stage privately outside live targets. Reject unsafe
archive paths and links before extraction. Verify understood trustworthy checksums where available. If the expanded
write set differs from approval, stop for a new plan.

Build one inventory across items, including mods, plugins, loader files, move sources and destinations, removals
where separately authorised, and directories to create. Reject duplicate or conflicting effects and unrelated
occupants. Save each affected existing regular file once before any change. Record absence explicitly for creations.
For a move preserve both prior states. Only remove proven operation-created directories when still empty.
Exclude untouched game files. Installation archives are separate. Imported records are never executable.

Use the installation's YAML choice, defaulting to a dedicated folder alongside game files. Alternatives are
ChillMelon's application data directory or a custom folder. Show the resolved location. Never switch on error.

- Resolve existing ancestors under guarded handles. Bind the chosen root and volume to the operation. Reject
  traversal, ambiguous names, case aliases, hard links, symlinks, junctions, reparse points and unsafe substitution.
  Check overlap with live targets, staging, other backups and store files, including aliases and nested roots.
  Isolate a private namespace per installation and operation. Create exclusively without replacing old evidence.
- Verify ownership, access controls and resistance to replacement for configuration, locks, stores, temporary files
  and backup data before storing sensitive details. Require separate informed consent for permission changes.
  Recheck at use. Locks cannot exclude arbitrary editors or privileged changes.
- Check supported storage, write, read-back and publication rights, available space and quotas on each volume.
  Enforce [file size and per-volume reserve checks](backup-format.md#destination-and-space) before each phase.
  Report the path and failure. Stop before game writes on any failed preparation check.

## Recovery record and backup lifecycle

Keep immutable plan contents and consumption, operation and backup IDs, installation UUID and root identity,
configuration revision, resource keys, destination identity, format version and ordered actions in protected SQLite.
Record item progress, timestamps, active intent, errors, rollback results and any source restore ID. Bind a versioned
manifest to that record by identity and digest. For each guarded relative path record its action, prior and expected
result type or absence, size and content digest where present, required attributes, identity evidence and private
payload key. Include intermediate states for multi-step moves. Reject unsupported metadata before applying.
Validate versions, bounds, uniqueness, containment, ownership and payloads again on read. A digest detects differences
but cannot prove ownership. Never take an absolute write target from a manifest.

| Backup phase | Evidence and permitted next step |
| --- | --- |
| Preparing | Intent exists. A partial ZIP cannot authorise a game change. |
| Verified | All payloads and manifest published, persisted and checked against the durable record. Pin for the operation. |
| Retained | Successful plan and complete verified set. Available for reviewed restore and subject to retention. |
| Quarantined | Missing, inconsistent, interrupted or uncertain evidence. Preserve all parts for review. |
| Cleanup pending | Durable deletion intent for an eligible set. Reconcile remaining owned files before marking removed. |

A failed plan can have a verified backup. Keep it pinned through resolution. After resolution require a separate
disposition for failed-plan data. Never count it as a successful plan.

## Lock and commit order

1. Discover candidate resources without holding a database transaction. Acquire stable OS-backed installation and
   resource locks in one deterministic total order across processes. Cover UUID, physical game tree, staging,
   backup roots and shared targets. Allow parallel work only for proven disjoint sets. Refuse uncertain overlap.
2. Take the separate YAML lock before storage access. Re-read authoritative settings, identity, resource set and
   outstanding blocks. If keys changed, release and plan again. Keep settings stable through dependent changes.
   Recheck game closure, approval, source and destination identities and contents before mutation.
3. For each short SQLite access take `operations.lock` through connection close. Never wait for another lock in a
   write transaction. Atomically consume the approved single-use plan and insert its operation and backup intent.
   Repeats return the retained operation or are rejected after result expiry. Never recreate a consumed plan.
4. Build and publish the [ZIP](backup-format.md) on the backup volume. Reopen the completed archive, verify
   its manifest and each file's SHA-512, then recheck sources. Commit verified readiness before the first
   game change. Never rely on an atomic move across volumes.
5. For each step commit prior evidence and intended effect first. Recheck preconditions, stage replacement bytes
   on the target volume, persist them and publish conditionally against the expected target. Require no-clobber
   creation. Refuse unsupported conflict protection. Persist changed names and contents, verify the post-state,
   then commit progress. Include temporary names and deletions in this protocol.
6. Verify the whole result before committing terminal success and retention eligibility together. Acknowledge only
   after persistence and clean close. Hold installation and resource locks from before active recording through
   durable final status. If persistence fails, stop work and leave unfinished evidence for restart inspection.

For a workflow also changing settings, lock resources then YAML then storage. First commit a separate SQLite intent
with protected prior YAML bytes, proposed revision and prior and intended business records. Replace YAML atomically,
persist and verify it, then commit business changes and completion together. On interruption compare both stores
under the same locks. Old/old indicates no visible change, new/old a partial transition and new/new a candidate
completion requiring matching commit evidence. Old/new or any third version needs investigation. Preserve edits,
block dependent work and require review before repair. Never retarget a UUID. Specify and test each combined
workflow separately before enabling it. Ordinary backup creation need not edit YAML.

## Failure and restart

Use the [API states](adr/0016-local-service-api-details.md). Internal phases refine these states.

| Observation | Action |
| --- | --- |
| Queued or running | A held or unavailable installation lock means liveness is unresolved. Report busy or unavailable. |
| Unfinished after acquiring the lock | Re-read under ordered locks. Treat as potentially interrupted, block changes and offer review. Never resume automatically. |
| Known failure before mutation | Verify no changes, record failure and remove only safely identified disposable fragments. |
| Known item failure during apply | Stop forward work. Enter rollback under running and undo the whole plan in reverse order, including earlier items. |
| Verified full rollback | Record failed with rollback success and per-item results. |
| Unsafe or failed rollback, unknown state or uncertain outcome | Block as recovery_required where recordable. Preserve evidence even if the store cannot record the block. |
| Durable succeeded | Return the recorded result. A lost reply never warrants reapplication. |

An error during commit, close, publication or flush may follow an actual effect. Stop before another write.
Reinspect under fresh guards when safe. For example, after replacing a mod but before recording progress, compare
the live file with both recorded images. A prior match is consistent with no net effect. An expected result is
consistent with a change awaiting progress. Neither proves who wrote it. A third image, missing expected file,
indistinguishable states or uncertain ownership is a conflict. Check all steps and durable records together.
Never infer terminal success, retry blindly or overwrite a conflict.

On restart check the protected local database and witness together. Missing, inconsistent or uncertain evidence
blocks all potentially affected installations, all if scope is unknown. An older matching pair can escape detection.
Follow [ADR 0025](adr/0025-local-history.md) for guided review and the discouraged last resort of force resync.
Preserve evidence, warn, preview and confirm before rebuilding records from current observations. Never change
game files or invent history during resync. Empty setup cannot clear a block.

## Rollback, reviewed recovery and restore

On known failure attempt every safe inverse, respecting dependencies. Restore verified originals only over proven
operation results or proven operation-caused absence. Remove a creation only when ownership and unchanged contents
are established. Journal each inverse with the same intent, persistence and verification steps. Stop dependent
inverses on conflict. Report unresolved paths and recheck the complete prior state. Interrupted rollback itself
requires review.

On restart show operation, installation, last confirmed step, uncertain effects, backup health and proposed inverses.
Ask whether external edits were expected. Offer to keep checked changes and update records, preserve current
state and restore a verified backup, or defer with the block intact. Require approval and a closed game before
recovery. Reacquire locks and repeat checks after review. Explain any missing evidence or access problem.
Clear a block only after verified resolution and durable recording.

For voluntary restore pin a retained set for the same installation. Preview additions, replacements and deletions
against current files and the saved post-plan state. Flag newer edits and unrelated occupants. Leave conflicts
untouched for separate resolution and refresh the preview. Apply only a newly approved plan with the game closed,
its own backup of current files and the same rollback protocol. Preserve the source throughout.

Apply [ADR 0030](adr/0030-retention.md). Default to three successful-plan backups per installation and the
last three operation logs. Both counts are configurable. Allow indefinite pins, show usage and impose no cap.
Prune oldest eligible excess under lock. Immediately exclude incomplete or failed backup artefacts and delete
them once safely identified as disposable. Preserve unresolved evidence independently of log pruning. Record
cleanup intent, verify removal and report failures. Never expire single-use protection.

## Evidence required before release

Use temporary homes, synthetic games and independent before/after inventories on native Linux and Windows.
At each boundary above, including YAML replacement, backup publication, inverse steps, cleanup and final reply,
pause a child before and after the effect and its progress commit. Kill with SIGKILL or TerminateProcess.
Restart twice, including a second interruption during recovery. Assert no replay, no premature success, unchanged
unrelated files, intact pinned evidence and either a verified result or a visible block.

- Inject disk full, short writes, denied access, failed flush and close, detached backup volumes, damaged manifests,
  changed targets and missing stores. Race duplicate requests, shared roots, lock timeouts and holder death.
  Verify refusal preserves evidence and a live holder is never declared interrupted.
- On Linux test ownership, modes, sticky ancestors, link swaps and file and parent directory fsync failures.
  On Windows test effective DACLs, inheritance, junctions, sharing violations, FlushFileBuffers and name publication.
  Use separate unprivileged accounts and authorised controls. A flushed file alone does not prove durable naming.
- Separately interrupt disposable systems around SQLite finalisation, file publication and directory updates.
  After reboot compare acknowledged states with independent inventories. Record OS, SQLite build and VFS,
  filesystem, mount or volume settings, device and surviving caches per run. Process kills and injected faults
  cannot prove power-loss durability. Qualify each storage path independently, including mixed volumes.
  Limit claims to tested failure boundaries. Keep unqualified paths disabled.

## Open decisions and dependent pull requests

Each step depends on the preceding gates. Keep mutation disabled until the full workflow qualifies.

1. Test protected access, witness ordering, history loss, restricted writes, migration and durable commits
   before sensitive records. Leave original database replay deferred.
2. Implement [ordered locks](resource-identity-and-locking.md) and configuration protection. Test cross-process
   exclusion and cross-store reconciliation before adding single-use records and restart blocking.
3. Select ZIP encoding and bounds. Test inventory and verified publication before any game writer.
4. Choose conditional replacement primitives and conflict rules. Build a fixture-only apply and inverse engine
   with interruption tests, then reviewed recovery and restore. Define evidence needed to clear each block.
5. Test retention, pins, safe classification and interruption during deletion.
6. Run the full platform matrix and review evidence per profile before enabling any supported mutation path.
