# 0023: SQLite durability and interrupted-transaction recovery

- Status: Proposed
- Date: 2026-12-19
- On 2027-01-01 [ADR 0025](0025-local-history.md) and [ADR 0026](0026-store-durability.md) settled local
  history, resync policy, DELETE with EXTRA and support targets. The original options below are retained
  for history. No approval of in-place recovery or qualification of any platform follows.

## Context

[ADR 0021](0021-configuration-and-operation-storage.md) makes YAML authoritative for installation settings and SQLite
the shared operation store. [ADR 0022](0022-operation-storage-and-recovery-coordination.md) requires protected storage,
explicit missing-store handling, OS-backed coordination and conservative reconciliation. [ADR 0009](0009-backup-and-recovery.md)
requires durable recovery evidence before any game-file change. This proposal supplements those decisions. It covers
recovery of the SQLite store and the guarantees a future operation coordinator may rely on. Operation schemas,
migrations, plan retention, backup formats, file mutation, rollback and cross-store protocols need their own review.

## Existing evidence

The following checks describe the identity-only store. They do not qualify a storage profile.

| Area | Current behaviour and implications |
| --- | --- |
| Bootstrap | `initialise()` requires caller confirmation and valid configuration. It refuses existing live-name sidecars, builds a version 1 database containing only `storage_identity`, commits, closes, synchronises the staged file and publishes without clobbering an existing database. There is no explicit parent-directory sync after publication or verified Windows metadata equivalent. The API relies on the caller to warn about history loss. |
| Validation | `validate()` refuses existing sidecars and WAL-format headers before opening SQLite, then validates the identity and integrity under the storage lock. It does not verify an exact schema or distinguish rollback journal modes. A read-only WAL connection can require or create auxiliary files under SQLite's rules. [SQLite on read-only WAL](https://sqlite.org/wal.html#read_only_databases) |
| Writable check | `check_writable()` refuses pre-existing `-journal`, `-wal` and `-shm`, checks the rollback-format header, validates through a read-only connection, rechecks sidecars, opens the guarded writer and verifies it is writable. The header distinguishes rollback format from WAL and cannot distinguish rollback journal modes. The writer sets and checks `temp_store=MEMORY`. There is no explicit production journal or synchronisation policy and the function releases all guards before returning. A hot journal therefore blocks this check. [SQLite file format](https://sqlite.org/fileformat.html#the_database_header) |
| Protection and tests | The stable exclusive `operations.lock` has a ten-second acquisition timeout and is held through SQLite close. Linux checks private files and protected path components, with a no-follow SQLite open. Windows checks DACLs and holds ancestor and database handles that deny delete sharing. Tests exercise live sidecar checks, ordinary rollback, WAL, lock contention and concurrent initialisation. A later test-only fixture exercises SQLite recovery on a disposable copy after killing a transaction writer. The separate-user Windows probe includes the lock file in source. Its result for the reviewed revision was not independently verified. |

Source references for the current behaviour are the [store implementation](../../crates/chillmelon-core/src/operation_store.rs),
[integration tests](../../crates/chillmelon-core/tests/operation_store.rs) and
[Windows access probe](../../tests/windows-effective-access/validate.ps1).

### What the tests establish

| Implementation path | Integration test | Limit |
| --- | --- | --- |
| `initialise`, `require_database` | `missing_store_never_creates_anything_implicitly`, `initialisation_preserves_orphaned_sqlite_sidecars` | Refusal protects remnants. It cannot detect an older valid restore. |
| `refuse_existing_sidecars`, `check_rollback_database_header` | `validation_preserves_existing_sidecars_and_refuses_wal_mode`, `writable_check_preserves_existing_sidecars_and_refuses_wal_mode` | A clean header cannot attest to the last writer's sync setting. |
| `open_existing_writable`, `validate_database` | `writable_check_preserves_hot_journal_and_sqlite_recovers_a_copy`, `sqlite_retains_committed_identity_after_writer_termination` | The child flushes dirty pages before termination. Only the control commits first. Process death leaves OS caches alive and cannot prove power-loss durability. |

### Synthetic journal pairs on Linux

In `compare_paired_and_swapped_hot_journals`, each writer was killed after its pending identity reached the main
file. A and B denote the two committed identities. Only disposable copies were opened for SQLite recovery.

| Main file | Journal | Expected identity | Read identity |
| --- | --- | --- | --- |
| A | A | A | A |
| B | B | B | B |
| A | B | A | B |
| B | A | B | A |

All four copies opened and closed successfully. Each returned `ok` from `PRAGMA integrity_check` and lost its
copy of the journal. On all four sources, `validate` and `check_writable` each refused the journal and left both
files byte-for-byte unchanged.

In these two swaps, integrity passed despite the unexpected identity. The test logs swapped outcomes without
requiring SQLite to repeat them. This Linux run used fakeroot and the rustix libc backend for UID mapping.
It does not establish behaviour for other pairs, Windows or power loss.

### Synthetic stale journal on Linux

In `observe_stale_journal_after_a_newer_commit`, a temporary database's old hot journal was captured after an
interrupted write. The matching pair recovered the old identity on a disposable copy. The temporary source was then
recovered and given a newer committed identity; the test deliberately reattached the old journal to that same
database. Both ChillMelon checks refused the resulting set and preserved its bytes.

On a disposable copy of that stale pair, SQLite restored the old identity rather than the newer committed one,
returned `ok` from `PRAGMA integrity_check` and removed the copied journal. This is one Linux observation, not an
assertion that every stale journal behaves this way or evidence of power-loss durability. The test records the
outcome without requiring SQLite to repeat it.

### Protected history trial

In the [disk replay study](../operation-store-qualification.md#protected-history-and-disk-replay), a test-only
witness blocked writes after a database-only restore on Linux and Windows. Both guests accepted a matching
old pair on read. The pair alone cannot prove freshness. Replay did not establish acknowledgement timing
or qualify either profile for automatic recovery.

## Recommendations for review

Keep sensitive records disabled on each profile until its evidence gates pass. Keep automatic recovery of the
original database deferred even if a profile qualifies.

### Journal mode and connection policy

Prefer single-database rollback journalling with `journal_mode=DELETE` and `synchronous=EXTRA` for clean writers.
The existing exclusive storage lock limits the concurrency benefit of WAL. `DELETE` normally removes
the journal at commit and gives ordinary access a simple rule. Inspect the guarded database and sidecars before
any SQLite access and accept only a supported rollback-format store with no existing sidecars. Return a diagnostic
directing the caller to guarded recovery or review if evidence exists. This preflight is now applied to `validate()`.
Report WAL headers even when sidecars are absent.
Preserve `-wal` and `-shm` together with the main database when present, since the WAL can hold committed
transactions. Never switch an unexpected live store to `DELETE` to make it open. [SQLite WAL files](https://sqlite.org/wal.html#the_wal_file)

For clean writers, set and verify the effective journal and sync settings before any application transaction or
acknowledgement. Specify the configuration sequence for the recovery connection separately, since schema access or a
journal-mode pragma can reach the pager and trigger rollback before ordinary validation. Verify settings on each
relevant connection. Use typed, parameterised queries and separate migration access. Evaluate and verify
`foreign_keys=ON`, `temp_store=MEMORY`, `trusted_schema=OFF` and defensive mode as applicable. Exclude arbitrary SQL,
extensions and `ATTACH` from the supported path. Protect temporary, staging and evidence files from creation through
disposal. Memory-backed temporary storage does not cover rollback journals. [SQLite pragmas](https://sqlite.org/pragma.html),
[SQLite connection configuration](https://sqlite.org/c3ref/c_dbconfig_defensive.html)

Read back `delete` and synchronous level `3` outside a transaction on every writer, including staged creation.
On refusal, mismatch or an unavailable setting, close without starting the transaction. Never fall back to a
weaker setting. After close, treat any remaining sidecar as unexplained until reviewed.

### Guarded recovery and lock lifetime

Defer automated recovery of the original SQLite database beyond the initial release. Protected, explicitly requested
copy-only diagnosis is a candidate for the initial release, subject to a reviewed capture, privacy and retention
design. Diagnosis must not alter or promote over the original file set or claim that a successful SQLite open proves
the pair is correct. The steps below describe a possible future recovery path, not permission to implement it now.
These decisions concern SQLite storage and do not weaken the game-file backup and recovery requirements of ADR 0009.

1. Use a distinct, explicitly invoked recovery path. Acquire the stable exclusive `operations.lock`, retain the
   platform path guards and require external clients to be stopped. Take a guarded inventory of the main file and
   sidecars before the first SQLite access that could read the pager. Verify protected paths, ownership, file type,
   links, permissions or DACLs, and supported volume and main-file format. Inspect for unexpected related artefacts,
   including multi-database journals. Handle unexplained staging artefacts as evidence when relevant.
2. Establish eligibility before permitting any in-place write. A private file named `-journal` can belong to a live
   writer, be cold, truncated or malformed, or come from another database. File names, permissions and a plausible
   header are insufficient to establish a matching pair. SQLite decides whether to roll back. ChillMelon must
   neither implement page replay nor treat SQLite's willingness to open a pair as proof of its provenance. Where
   identity or schema cannot be trusted before rollback, investigate only on a protected working copy of the
   quiescent pair under a reviewed evidence procedure. Keep the originals intact when eligibility remains unclear.
   A store UUID alone cannot establish that a journal belongs to a particular interrupted transaction; investigate
   independent transaction-specific evidence and its crash ordering before relying on it.
   [SQLite hot-journal handling](https://sqlite.org/lockingv3.html),
   [SQLite on mismatched journals](https://sqlite.org/howtocorrupt.html)
3. For an eligible case, let the bundled SQLite pager perform rollback through a guarded read/write connection
   without create. Do not pre-empt SQLite by deleting, truncating or renaming any unexplained sidecar. Keep the
   directory and database guards through close. On Windows, journal inspection handles must allow SQLite's own
   cleanup or be closed at the appropriate point under retained guards and the exclusion policy. On Linux, avoid
   raw opens and closes of a database inode while a connection in the same process holds POSIX SQLite locks.
   [SQLite on POSIX descriptor closes](https://sqlite.org/howtocorrupt.html)
4. Under the same storage lock, verify the effective mode, application ID, supported version, expected schema,
   `integrity_check`, and `foreign_key_check` where relevant. Close SQLite before releasing the lock, including
   on errors, and check the resulting sidecar state after close. A future coordinator must inspect unfinished
   operations and durable intents and keep conflicts blocked until assessed. If liveness checks require an installation
   or resource lock, release the storage guard first and re-read under the earlier locks. Preserve ADR 0022's resource
   and YAML ordering before SQLite. Never wait for another application lock inside a write transaction.

SQLite rollback can restore database consistency. Installation liveness depends on its own OS lock. A held or
unavailable installation lock cannot establish interruption. With that lock acquired, re-read a still-unfinished
operation and offer review. Release of `operations.lock`, a PID, elapsed time and a clean database cannot establish
that game files are safe. ADR 0022 requires the installation lock from before active work is recorded until its
final state is durable. Keep storage locks and SQLite transactions scoped to database access.

### External clients and evidence

Route supported inspection through protected snapshots. Require all external SQLite clients
(including database browsers) to be closed throughout live access and recovery. `operations.lock` coordinates
ChillMelon processes. SQLite locks can expose contention, but an idle external client can acquire a lock later.
Neither successful locking nor user confirmation proves exclusion.
Treat `BUSY`, relevant sharing violations or changes during preflight as a reason to stop, report and re-inspect on
a fresh attempt. Where the exclusion assumption cannot be met, keep live recovery blocked. The protection boundary
covers other unprivileged users and cooperating processes. Same-user malicious software and privileged users are
outside it.

For inspection, a future supported export can provide a protected, consistent SQLite snapshot from a healthy store.
A raw capture of a recovery candidate needs a verified quiescent source and the matching database and sidecars.
Treat that capture as evidence and protect, verify and synchronise it before relying on it. An online snapshot and
raw crash evidence have different purposes. Copying only the main file from a live store can lose data.
Keep unresolved evidence until the user explicitly chooses to delete it after being informed of the consequences.
Never silently or automatically delete unresolved evidence to enforce a quota; stop new captures and report the
limit instead. Deleting evidence does not resolve an interrupted operation or clear its block. The evidence location,
quota, resolved-evidence retention, copy publication and consent details remain open.
[SQLite Backup API](https://sqlite.org/backup.html),
[SQLite on copying live stores](https://sqlite.org/howtocorrupt.html)

### Durability and ordering

- SQLite's rollback protocol persists recovery data before overwriting database pages, flushes the changed database
  and finalises the journal. `EXTRA` asks the VFS to synchronise the directory after journal unlink in `DELETE` mode.
  The bundled `libsqlite3-sys` 0.40.0 amalgamation (SQLite 3.54.1) has `unixDelete` attempt a directory sync when
  enabled and requested, while tolerating an inability to open the directory. Its `winDelete` ignores `syncDir`.
  A successful pragma read-back establishes the setting. Durability requires evidence for the actual VFS, device
  and filesystem path. [SQLite atomic commit](https://sqlite.org/atomiccommit.html),
  [SQLite synchronous settings](https://sqlite.org/pragma.html#pragma_synchronous)
- Treat initial publication and any later replacement or evidence copy as separate durability boundaries. On Linux,
  verify file and relevant parent-directory syncs and propagate failures. On Windows, verify file buffer flushes
  and the durability of publication and journal finalisation for the selected volume and APIs. A flushed staged
  file alone cannot establish that the new name survives a reset. [Linux `fsync(2)`](https://man7.org/linux/man-pages/man2/fsync.2.html),
  [Windows `FlushFileBuffers`](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers)
- For future operations, acknowledge a committed state only after its required persistence boundary. Before an
  external mutation, both the evidence needed to reconcile it and the required preserved prior contents must be
  durable. After the mutation, independently establish its durability and verify the resulting state before
  committing progress or terminal success. An interruption between an external effect and its progress commit
  requires reconciliation. An uncertain SQLite commit or close outcome cannot authorise a retry or reapplication.
  Reopen under the guards, resolve SQLite recovery and check the durable outcome before deciding what is safe.
  Exact orderings for YAML, backups and game files remain workflow decisions under ADRs 0009 and 0022.

The original candidates below are now joined by local Linux Btrfs under [ADR 0026](0026-store-durability.md).
Record the OS, mount or volume options, SQLite build and VFS, and the device, controller and VM cache or flush
assumptions. Require reliable locking and flushes through the storage stack. Network shares, synchronised folders,
removable storage, and unqualified filesystems or drivers remain outside initial support. Define how to detect or
document exclusions that cannot be identified reliably. A platform may remain blocked while the other qualifies.
Qualify Linux and Windows independently against the same safety requirements, using platform-specific tests because
their filesystems and SQLite VFS implementations have different durability behaviour.

| First profile to qualify | Evidence required before acknowledgement |
| --- | --- |
| Native Linux, local ext4 | Trace the selected Unix VFS through journal unlink and directory sync. Check file and parent sync after publication. If a directory open failure can be hidden, require a checked persistence barrier or keep the profile blocked. |
| Native Windows, local NTFS | Trace file flushes and test name publication and journal deletion across resets. Require a documented metadata guarantee or a separately qualified finalisation scheme. Do not infer one from `EXTRA`. |

### Failure handling and database loss

| Observation | Proposed handling |
| --- | --- |
| No sidecars, supported clean store | Use the normal guarded path. A successful check applies only to the current access. |
| Eligible paired hot rollback journal | Preserve the originals for now. A future guarded SQLite recovery path must revalidate and surface any need for application review; a second attempt must be safe after interruption. |
| Unexpected WAL, SHM, cold, malformed or mismatched journal, super-journal, links or unverified protection | Keep the original set intact, block writable access and report why. Preserve orphaned sidecars even when the database is absent. Never alter permissions without the separate consent already required by ADR 0022. |
| Timeout, `BUSY`, or Windows sharing violation | Report contention or an unavailable store. Retry only within a bounded policy at a known safe boundary. No timeout establishes that another process is dead. |
| Full disk, I/O, flush, rollback, close or post-check failure | Stop and preserve remaining evidence. If a write might have happened, treat the outcome as unknown and reconcile under a fresh guarded access before further work. Do not claim restoration on a failed check. |
| Missing or replaced store, stale restore, foreign, corrupt or unsupported version | Block affected work and preserve available evidence. Report setup, assisted review or repair as applicable. Do not overwrite or infer that an empty or nominally valid store contains complete history. |

#### Unknown commit outcome

Record a stable operation and step identifier with the intended effect before attempting that effect. On a lost
reply or uncertain commit, stop dependent work. Reacquire guards in ADR 0022 order and inspect the same identifier
only after clean validation. If sidecars prevent access, preserve them and stay blocked. A matching committed
step permits reporting only what it records. Compare independent backup and target evidence before resuming.
An absent step permits retry only with proven current history and proof no external effect occurred. Conflicting
or incomplete evidence requires review. Never replay a game-file change solely because a row is absent.

#### Missing or restored history

Reserve first-time setup for a confirmed new installation with no prior work. For existing installations, compare
the store with independently protected records of the last accepted generation and progress, where available.
Treat a gap, regression or unverifiable restore as lost history. Recheck on every restart. Clear each block only
after reconciling outstanding intents, backups and actual files and durably recording the reviewed outcome.
Where that cannot be done, keep the block across restarts.

Before any empty replacement, require the existing warning and explicit consent. With existing installations,
assess what independent evidence can be trusted and keep affected installations blocked until resolved. If the
affected set is unknown, block all potentially affected installations. Possible evidence includes operation-owned
manifests and incomplete staging. A store-generation identifier only helps if the expected value is trusted outside
the database. It cannot by itself detect an old restore of the same generation or correlated loss. If reliable
evidence is missing, require a separately designed user-reviewed resolution. Warning acknowledgement, imported
legacy records and creating a fresh database cannot clear the block.
The user must decide how to proceed when the outcome is uncertain, after reviewing the available evidence and
consequences. [ADR 0025](0025-local-history.md) now defines the resync option and
[ADR 0029](0029-recovery-and-external-edits.md) defines guided review. Evidence checks still need design.

## Original alternatives and remaining decisions

| Original review topic | Options and trade-offs at proposal time |
| --- | --- |
| Journal and commit policy | `DELETE` plus `EXTRA` gives a simple clean-store rule, at the cost of journal metadata I/O and an unresolved Windows durability boundary. `PERSIST` or `TRUNCATE` may reduce delete-related dependence on directory metadata, but leave a sidecar by design and require a different verified finalisation, protection and cold-journal policy. WAL with `FULL` is viable if concurrent reads justify checkpointing, persistent sidecars, recovery and snapshot complexity. `MEMORY`, `OFF` and lower sync settings do not meet the proposed durability bar. |
| Recovery eligibility and evidence | In-place rollback is deferred. Diagnosis on a protected copy keeps originals intact and can expose structural problems, but adds disk use and sensitive artefacts. Define the capture and retention rules, an evidence threshold for any future live recovery, and how to handle cold remnants. |
| External access | Operator-enforced exclusion is simple for a per-user store and cannot detect an idle client. Routing all supported access through ChillMelon and providing snapshots reduces accidental conflicts, but takes tooling and still leaves same-user direct file access outside the guarantee. Choose the control required for in-place recovery before shipping it. |
| Lost history | A fail-closed manual assessment requires no second store but can leave users blocked with little evidence. Protected independent generation or freshness evidence can help detect loss or restore, but introduces its own durability, ordering and repair problems. Decide what can clear a block when evidence is incomplete. |
| Platform qualification | Linux and Windows qualify independently against the same safety requirements. Decide which filesystem and hardware profiles to qualify, the Windows metadata strategy and the support policy before advertising durability. |

## Readiness gates and focused validation

1. **Before live SQLite recovery.** Approve journal settings, eligibility and evidence retention, external exclusion
   and the supported platform profile. Show that ordinary access preserves unexpected evidence, recovery retains its
   guards, and accepted cases produce a validated store. Have actionable outcomes for every failure class.
2. **Before sensitive records.** Verify restricted SQL and the schema and migration lifecycle, actual privacy of
   all live and transient artefacts, repeatable interruption handling, loss handling, and power-loss durability
   for each supported profile. Analyse privacy and durability failures as blocking conditions.
3. **Before game-file mutation.** Also demonstrate durable plan acceptance, resource and installation lifetime
   locks, recoverable backups, workflow-specific crash ordering, and interrupted application reconciliation under
   ADRs 0009 and 0022. The SQLite tests alone cannot satisfy this gate.

For each profile, retain a review record linking the exact build and storage settings to test logs, fault points,
expected states and observed results. Include a stale but structurally valid restore and a restart after empty
replacement. Both must retain the affected blocks. Missing evidence, a privacy failure, loss of acknowledged data
or an ambiguous result that allows further changes fails the sensitive-record gate. Repeat affected checks after
a profile change.

Use temporary homes and synthetic data on native Linux and Windows. Capture the old and expected new committed
states independently. Drive child processes with handshake barriers, and use fault hooks where a boundary inside
SQLite or the VFS needs deterministic observation.

| Evidence | Focus and pass condition |
| --- | --- |
| Process termination on both platforms | Kill an independent writer during a transaction with a verified hot-journal fixture and after commit but before replying. Include an early uncommitted case before a durable journal exists. Confirm the OS releases its lock, ordinary access preserves a hot journal, and guarded rollback exposes exactly the previous committed state. The acknowledged control and the post-commit kill expose the complete new state. Kill recovery after rollback begins and verify safe retry. Use Linux `SIGKILL` and Windows `TerminateProcess` or an equivalent abrupt kill. Merely finding `-journal` is insufficient to prove a fixture exercised rollback of overwritten pages. |
| Refusals, locks and injected errors on both platforms | Test live cooperating and external clients, timeout, WAL with and without sidecars, orphaned or mismatched journals, incorrect schema and missing stores. Compare file sets and contents for preflight refusals. Inject full disk, write, sync and close failures around commit and recovery. Require bounded diagnostics, no acknowledgement of an unknown outcome and preservation of remaining evidence. |
| Platform protection | On Linux exercise Unix ownership, umask, links and ancestor substitution. On Windows exercise DACL inheritance, effective identity, junctions and reparse points, and sharing violations during inspection and journal cleanup. On both, require an authorised access control and denial for a separate unprivileged user on database, lock, live sidecars and any evidence capture. |
| Abrupt system or storage interruption | On each proposed supported profile, use disposable VMs or a controlled storage rig. Interrupt around journal and main-file flushes, journal finalisation, recovery flushes and store publication. After reboot verify that acknowledged state survives, unacknowledged transitions expose a complete old or new state as appropriate, and ambiguous outcomes block further work. Document the interruption boundary and which caches survive. A VM reset with a live host cache supports only that configuration. Device power-loss claims need interruption of the relevant storage path or equivalent evidenced cache guarantees. |

Injected errors exercise handling. Process kills exercise recovery without normal cleanup while OS and storage
caches survive. Keep these results separate from power-loss evidence in the readiness review. Requalify material
changes to the bundled SQLite or to the supported VFS, filesystem and cache profile.

## Consequences and first implementation task

The ordinary-open restriction sacrifices previous WAL validation compatibility. Explicit recovery also
introduces a separate refusal path and requires a reviewed policy for retaining evidence. Until qualifying tests
and open decisions are resolved, the current bootstrap establishes access and identity checks only.

The first test-only change added a child-process fixture that leaves a genuine hot rollback journal using a temporary
version 1 database and synthetic values, with a post-commit control. Linux and Windows CI passed the preservation
and disposable-copy recovery checks. A cache flush shows the overwrite before the kill. The fixture provides a
reproducible input without adding a production recovery entry point or demonstrating power-loss durability.
