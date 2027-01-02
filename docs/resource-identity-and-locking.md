# Resource identity and locking

[ADR 0027](adr/0027-resource-locks.md) adopts this protocol under
[ADR 0022](adr/0022-operation-storage-and-recovery-coordination.md). The
[static identity fixture](../crates/chillmelon-core/tests/resource_identity.rs) supplies examples only.
Sensitive records, game changes and automated recovery of the original database remain disabled.

The existing [configuration store](../crates/chillmelon-core/src/configuration_store.rs) and
[operation store](../crates/chillmelon-core/src/operation_store.rs) protect separate accesses.
Neither guard reserves a game. Put the following protocol in the shared core for GUI, CLI and service, including
maintenance and recovery. A successful probe grants no later access.

## What conflicts

Build one inventory for the whole plan, including reads that must stay stable, inverse steps and cleanup.
Use exclusive claims on these units unless specified. Compare against configured roots, retained evidence,
unfinished claims and the plan itself. A lock can serialise valid uses. It cannot make an unsafe layout valid.

| Resource | Claim and scope |
| --- | --- |
| Installation | Stable UUID from [ADR 0021](adr/0021-configuration-and-operation-storage.md), never display name, Steam ID or path. Claim all involved UUIDs, including archive source and destination. Never reuse or retarget one. |
| Game | Entire validated physical game tree, even for one mod. Include loader, plugins, moves at both ends, removals and temporary names. Reject duplicate or nested installations even with different UUIDs. |
| Backup | Claim the chosen dedicated backup root across creation, restore, pinning and pruning. Serialise users of a shared root. Create private UUID/operation subtrees exclusively. Include old and new roots on settings changes and the original bound root on recovery. |
| Staging | Claim each staging parent, including download, extraction, rollback and destination-volume publication areas. Reserve unique operation children without replacement. Preserve unexplained leftovers. |
| Other files | Claim archive input and output, shared download areas and any other affected tree or name. Include the resolved [catalogue cache](adr/0024-shared-catalogue-cache.md) for refresh or stable reads, or verify a private immutable snapshot and freshness before use. |
| Control files | Reserve configuration, database, sidecars, lock directory and their temporary names against payload use. Access each store only through its dedicated protocol. No implicit Steam or Proton changes. |

Use the selected backup location without fallback. Allow a dedicated alongside-game backup child only as a
reserved subtree excluded from live targets, covered by the game claim. Likewise isolate application-data backups
from control files. Permit owned publication temporaries under their target claim. Reject other cross-role nesting,
including staging over backups. Check this before merging claims. Do not assume free space is reserved by a lock.

## From names to keys

1. Resolve absolute paths component by component from a trusted volume root. Hold guarded handles through use.
  Check type, owner, access and replacement protection. Reject traversal, symlinks, junctions, reparse points,
  multiply linked files, ambiguous names and unexpected mount crossings. Never compare display strings as proof.
2. For each existing component capture the qualified volume identity and native object ID from its handle.
  Claim both the object and its name slot (parent identity plus filesystem comparison name). A replacement changes
  the object but still contends on the slot. Use the same key space across roles. Keep the whole ancestry chain.
3. For a missing suffix claim the first absent slot exclusively, covering all future descendants. Require a proven
  absence, not an access error. Create under guard without clobbering, verify each new binding and retain the slot.
  A later resolver must claim that slot even after creation. Unexpected occupants invalidate the plan.
4. Take shared claims on strict ancestor objects and slots and exclusive claims at each selected root or leaf.
  Thus a child conflicts with a parent writer while siblings can proceed. Compare components, so Game and Game2
  are siblings. Reject aliases within the plan and ambiguous ancestry across mount views. If two views cannot
  provably yield common keys for overlapping resources, refuse both uses. Never fall back to a UUID-only lock.

Use a versioned binary tuple with a kind byte and length-prefixed fields in fixed byte order. Encode UUIDs as
16 bytes. Use native names only on qualified case-sensitive volumes, otherwise require a proven comparison key
covering case, Unicode and short names, or refuse. Never apply display-name folding to paths. Derive bounded
lock filenames from a stable digest of the tuple. A collision must only add contention. Store full bindings and
expected contents in protected evidence once permitted. Object IDs may be reused after restart. Reopen and compare
all bindings and evidence before trusting them. Unknown identity or overlap blocks all potentially affected work.

## One acquisition order

Use one protected, stable per-user lock directory under `.chillmelon`. Require a common home, lock protocol and
filesystem view. Reject unsupported shared homes, multi-user targets, mixed protocol versions and network stores
unless common exclusion is proved. Require older writers and external SQLite clients to be stopped.
Use persistent private regular files created or opened safely, never unlinked on release. Reject links and
replacement. Use compatible OS shared/exclusive locks plus matching in-process exclusion across threads.
Keep handles non-inheritable, owned by one coordinator. Do not reopen recursively or upgrade locks.

1. Discover candidates using separate short snapshots. Close and release every discovery guard before ordering.
  Include recorded and current resources. Deduplicate by final lock filename, strongest mode wins.
2. Acquire installation locks by ascending UUID bytes, then physical locks by ascending unsigned filename bytes
  across all roles. For each take local then OS exclusion. Retain both. Never append a discovered key out of order.
3. Take `config.lock` shared for dependent reads or exclusive for edits, through the last dependent effect and
  final recording. All settings writers must participate. A standalone writer must release and restart from
  discovery if it needs resources. A lock-free offline snapshot cannot authorise work.
4. Take exclusive `operations.lock` for each short store access, through connection close. Only then begin SQLite
  work. Never wait for another application lock inside a transaction. Release storage between file steps.
  Store-only polling must close before probing liveness. Release all guards in reverse order.

Use one monotonic ten-second budget for initial acquisition including local waits, YAML and first store open.
Use bounded try-lock retries with the remaining budget. Give each later store acquisition at most ten seconds.
This bounds contention, not stalled I/O. On timeout report the busy class without leaking paths. On access errors
report unavailable. Unwind partial acquisition without consuming a plan. After acceptance stop on lost protection
or failed persistence, preserve evidence and leave unresolved work blocked. Never steal locks or expire a holder.

## Revalidation and durable boundaries

Under the ordered guards re-read authoritative YAML, compare exact approved revision and settings, UUID mapping,
game validity, backup selection, catalogue inputs, roots, expanded effects and recovery blocks. Rebuild keys from
guarded paths. On drift release and rediscover, requiring new approval for changed plans. Recheck bindings,
contents, game closure and settings immediately before effects. External editors can still race checks.
Require conditional publication or refuse. After an effect, drift means stop and reconcile, never redirect rollback.

Atomically consume the plan and record the active operation, claims and backup intent under the installation lock.
On duplicate submission consult the retained result first and recheck in the transaction. Return the same operation
or reject after expiry. Follow the [backup protocol](backup-and-recovery.md) for verified durable originals,
step intents, persisted effects, progress and whole-plan rollback. Retain resource locks through rollback and
durable terminal recording with clean close. On uncertain commit or close stop, quiesce workers and preserve the
unfinished intent for inspection. Do not acknowledge success or keep writing after releasing locks.

For a settings change spanning both stores, claim the union of old and proposed resources and exclusive YAML.
Commit a protected SQLite intent with prior YAML bytes, proposed bytes, revisions and both business images.
Persist and atomically replace YAML, persist its directory entry and verify. Commit business changes and completion
together. Reconcile under the same locks after interruption, comparing YAML first and business state second.

| Observed pair | Interpretation |
| --- | --- |
| Old / old | No visible business effect. Preserve pending intent for review. |
| New / old | Partial change. Block dependants pending reviewed repair. |
| New / new | Require matching durable completion and current history before reporting completion. |
| Old / new, third image or missing proof | Preserve both stores and block. Never overwrite manual edits. |

Specify each workflow separately before enabling it. Do not hold locks across user review. Reacquire and revalidate.

## Restart and store prerequisites

Read candidate records under short store protection, release it and reacquire the full ordered set. A held UUID
lock means potentially live even after a long delay. Timeout or access denial proves nothing. Neither PID, lock
file existence nor a stale timestamp decides liveness. After acquisition re-read the same operation and claims.
A terminal result may have landed meanwhile. Treat remaining queued or running work as potentially interrupted.
Block overlapping operations even under other UUIDs. Preserve evidence, surface recovery_required where safe and
offer reviewed recovery only. Never replay. Unknown states block. A second restart must retain the same barriers.

Require approved restricted writes, schema and migration checks, protected transient files, external exclusion,
[local history checks](adr/0025-local-history.md) and [qualified durability](adr/0026-store-durability.md).
Use DELETE with EXTRA. Preserve unexpected sidecars without replay. Check the protected database and witness
on restart. A matching older pair may go undetected. Missing or uncertain evidence blocks all potentially
affected work. Follow [guided recovery](adr/0029-recovery-and-external-edits.md), including revalidation after
review. Empty setup, lock ownership and warning consent cannot clear a block. Verify and durably record resolution.

## Implementation and evidence gates

1. Extend fixture-only identity and overlap tests. In parallel qualify the protected store per platform.
2. After identity, implement ordered guards and thread/process tests. Then add configuration revalidation and
  simulated cross-store transitions. Keep production writes disabled.
3. After both guard tests and store approval, test single-use admission, durable claims, restart and block retention
  against synthetic stores. Require privacy and durability evidence before sensitive records.
4. After admission, integrate verified backups, apply, inverses, restore and cleanup in fixtures. Require separate
  review of each crash sequence and native profile before any game changes.

Use temporary homes and synthetic trees on native Linux and Windows. Synchronise children with barriers.
Compare independent before/after inventories, including unrelated files and pinned evidence.

| Experiment | Required observation |
| --- | --- |
| Pause GUI after admission. Race CLI and service on the same plan, then expire its result. | One consumption, same retained ID, rejection after expiry. |
| Hold parent, race child and reverse the order. Race two UUIDs on one game, backup, stage or archive. | No overlapping critical sections. Invalid layouts refused. Disjoint siblings both reach a barrier before release. |
| Request A/B and B/A, repeat in threads, hold the last key past deadline. | No deadlock, bounded timeout, partial locks reusable, no plan consumed by loser. |
| Create a missing ancestor mid-discovery, swap a link or volume, edit YAML before admission and after intent. | Revalidation stops stale effects. No retargeting or lost edits. |
| Pause a live holder, deny probes, then kill it before and after each progress commit and during rollback. | No false interruption. OS releases locks. Two restarts show durable outcome or block, never replay. |
| Race prune against restore. Inject full disk, failed sync, close and late store timeout. | Pins survive. No false success. Uncertain evidence remains blocked. |
| Kill around intent, YAML rename and business commit. Substitute stale history or a hot journal. | All pair outcomes above, unchanged sidecars and no automatic repair. |

Resolve on Linux whether mount namespaces, bind mounts, casefold directories and inode reuse can be detected or
excluded, and test descriptor duplication, fork and directory sync. On Windows qualify volume and file IDs,
UNC and drive aliases, 8.3 names, per-directory case rules, DACLs, handle sharing and durable rename semantics.
Test lock substitution with a separate unprivileged account and an authorised control. Decide how to exclude
alternate homes and incompatible writers. Leave unproved profiles disabled. Separately interrupt disposable
systems at flush and publication boundaries. Process death alone cannot establish power-loss durability.
