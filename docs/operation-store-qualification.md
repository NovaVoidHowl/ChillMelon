# Operation store qualification

[ADR 0025](adr/0025-local-history.md) selects local history checks. [ADR 0026](adr/0026-store-durability.md)
selects the clean writer baseline and target filesystems. Other parts of
[ADR 0023](adr/0023-sqlite-durability-and-interrupted-transaction-recovery.md) remain proposed.
No profile qualifies here. Keep sensitive records and game changes disabled. Defer automated recovery of
the original database even after storage qualification.

The [guarded writer](guarded-operation-writer.md) and [recovery tests](guarded-operation-recovery.md)
exercise synthetic operations. The public identity store does not gain their test authority. The dated results
below describe specific revisions. No fixture demonstrates safe live recovery or physical power-loss durability.

## Verified baseline at 45f18518

[ADR 0021](adr/0021-configuration-and-operation-storage.md) assigns settings to YAML and operations to SQLite.
[ADR 0022](adr/0022-operation-storage-and-recovery-coordination.md) requires explicit setup, protected access
and separate installation locks for future operations.

- The [store](../crates/chillmelon-core/src/operation_store.rs) stages version 1 with only `storage_identity`.
  It closes SQLite, syncs the file and publishes without replacement. No explicit parent sync follows publication.
  Writers check `temp_store=MEMORY`. Production code does not pin journal mode or synchronous level.
- `validate` and `check_writable` reject existing sidecars and WAL headers before SQLite access. The latter
  checks identity and integrity read-only, checks sidecars again and tests writable access. Neither establishes
  exact schema or fresh history. The exclusive `operations.lock` waits up to ten seconds and covers close.
  A returned check grants no future access.
- In the [tests](../crates/chillmelon-core/tests/operation_store.rs), `worker_writes_before_termination`
  uses DELETE and FULL. It flushes dirty pages before signalling. The hot-journal test checks pending bytes
  in the main file, preservation on refusal and the old identity after SQLite rollback on a copy.
  The committed control retains the new identity after process death.
- ADR 0023 records Linux observations from `compare_paired_and_swapped_hot_journals` and
  `observe_stale_journal_after_a_newer_commit`. Swapped copies returned the other identity. A stale journal
  from the same database undid a newer commit. Integrity passed. These are recorded examples, not portable
  assertions. Neither identity nor integrity proves a journal belongs to the interrupted transaction.

## Policy and proposed engineering checks

The accepted baseline does not settle every connection setting, evidence format or recovery procedure.

### Clean writers and inspection

Use one database with `journal_mode=DELETE` and `synchronous=EXTRA`. The exclusive lock limits WAL's reader
benefit. DELETE normally leaves no journal. PERSIST and TRUNCATE require rules for surviving journals. WAL needs
checkpoint, snapshot and sidecar recovery rules. Reject weaker settings and silent fallback.

1. Require external SQLite clients, including browsers, closed throughout live access. Offer only a protected
  consistent snapshot of a healthy store for inspection. An idle client can act after a successful lock.
  Confirmation cannot prove exclusion. If exclusion is doubtful, stop. On BUSY, sharing violations, timeout
  or changed files, report contention and repeat preflight only on a fresh bounded attempt.
2. Under the storage lock and path guards, check the volume, files, links, ownership and permissions before
  pager access. Refuse unexpected staging, journals, WAL, SHM, super-journals or WAL headers. Preserve the set,
  including orphans. Never convert a suspect store or open it to see whether SQLite will roll back.
3. On every clean writer including setup and migration, set and read back `delete` and `3` outside transactions.
  Verify memory temp storage, foreign keys on, trusted schema off and defensive mode on. Refuse mismatches.
  Allow only typed, bound statements and separately reviewed migrations. Prohibit extensions and ATTACH.
  Check application ID, version, exact expected schema, integrity and foreign keys on existing stores.
4. Verify live artefacts, commit, check close and inspect remaining files under guard. Require the profile's
  persistence barriers before acknowledging. Stop on unexplained remnants. Keep originals unchanged during
  diagnosis. Only after separate approval capture a quiescent complete set privately, sync and verify it,
  then investigate a disposable duplicate. Never promote it. Stop at quota and retain unresolved evidence
  unless the user explicitly approves deletion after warning. Deletion cannot clear a block.

### Unknown outcomes and lost history

Take installation and resource locks in deterministic order, then YAML when needed, then short storage locks.
Never wait for another lock inside a write transaction. Hold resource locks through durable final status.
A busy installation lock leaves liveness unresolved. Once acquired, re-read unfinished work for review.

Atomically consume the plan and record its operation. Persist stable plan, operation and step IDs, intended
effect and prior evidence before any effect. Persist and verify each effect before recording progress.
On a lost reply or write, sync, commit, rollback or close error, stop dependent work. Preserve evidence.
Reinspect under fresh ordered guards, without creating a store. Apply the history check before trusting rows.

| Finding | Permitted outcome |
| --- | --- |
| Current history, matching committed step | Report only the recorded state. Compare manifests, backups and targets before any further work. Return a retained terminal result once verified. |
| Absent step | Consider a fresh database attempt only with proven current history, valid authority and proof of no effect. Never replay an external change from absence. Reject expired or consumed plans even after result cleanup. |
| Conflicting evidence, inaccessible store or uncertain effect | Preserve the block across restarts. Require review. Never infer success or roll back blindly. |

Reserve setup for confirmed first use. Check the protected local database and separate local progress witness
on every restart, after unexpected shutdown and before use. Missing, inconsistent or uncertain evidence blocks
all possibly affected installations, all if scope is unknown. Fail closed even if SQLite cannot save a block.
A matching older pair can evade detection. This accepted limit rules out claiming independent freshness.

Prefer [guided review](adr/0029-recovery-and-external-edits.md). Test the last-resort
[force resync safeguards](adr/0025-local-history.md) separately. Verify preservation, preview, confirmation,
no game edits, no invented history, durable resolution and continuing blocks for uncertain paths.

## Qualification procedure before sensitive records

Run each candidate independently on disposable native systems with synthetic homes. Exclude network, synced,
removable, redirected and unknown paths. Refuse unverified profiles. Test profile detection against aliases
and mount changes. Record assumptions that software cannot check. No result transfers between profiles.

1. Record revision, SQLite build and VFS, OS, filesystem options, device, controller, firmware, cache and flush
  settings. Keep expected old and new inventories and acknowledgement receipts on an independent observer.
  Run `cargo test -p chillmelon-core --test operation_store -- --nocapture` and
  `cargo test -p chillmelon-core --lib operation_store`. Repeat with a future instrumented candidate writer.
  Record actual pragma values. The existing FULL fixture alone cannot qualify EXTRA.
2. Exercise setup, each migration and normal writes. Reject wrong schemas, unknown versions, invalid references
  and disallowed SQL. Race writers, duplicate plans and lock-holder death. Hold an external transaction, then
  try an idle client that starts mid-check. Verify bounded refusal on detected conflicts. Compare names and
  bytes before and after refusals for orphan, cold, truncated, stale, swapped and WAL fixtures, including
  WAL headers without sidecars. Require unchanged evidence.
3. Inject short writes, full disk, denied opens, failed sync, close and rollback on both sides of commit and
  publication. Drop replies. Restore an older valid same-generation store, lose the witness, restore both
  together and replace with an empty store. Restart twice. Require a block on detectable gaps or uncertainty.
  Compare co-restores against the independent observer and report undetectable rollback separately. Never
  treat a matching pair as proof of acknowledgement.
4. Pause a child before journal creation, after journal sync and main-page overwrite, after commit before reply
  and after acknowledgement. Kill without cleanup. Verify lock release, old state before change, untouched hot
  evidence on ordinary access and complete new state after commit. Prove overwrite from pending bytes.
  On a matched disposable copy require exactly the old state after rollback. Interrupt copy rollback and repeat
  safely. Process death leaves system caches alive.
5. Separately cut power on a controlled disposable storage path around journal sync, main sync, unlink,
  directory updates, rollback flushes on copies and staged publication. Reboot and inventory before pager access.
  Require every acknowledged transition to survive, including published names. Allow only complete old or new
  states at uncertain commit boundaries after matched-copy assessment. Block ambiguous outcomes. A VM reset
  with surviving host caches covers only that reset. Require device interruption or equivalent documented
  cache guarantees for device claims. Fault injection alone cannot qualify power loss.

### Platform-specific runs

- **Native Linux, local ext4 and Btrfs.** Run separately. Use SIGKILL. Exercise ownership, mode 0700, umask,
  sticky ancestors, hard links, symlinks and path swaps. Trace file sync, unlink and parent directory fsync
  through publication and finalisation. ADR 0023 notes that Unix SQLite can tolerate a failed directory open.
  Force that failure. Keep checked parent directory sync. On Btrfs test snapshots and matching and mismatched
  restores separately. A subvolume file restore does not establish behaviour after a mounted root swap.
- **Native Windows, local NTFS.** Use TerminateProcess. Extend the
  [access probe](../tests/windows-effective-access/validate.ps1) across inherited and explicit DACLs,
  impersonation, junctions, reparse points and delete-sharing conflicts through close. Trace FlushFileBuffers,
  publication and journal deletion. ADR 0023 reports that winDelete ignores syncDir. Require documented
  metadata guarantees and reset evidence or qualify another finalisation scheme separately.
- On both, prove authorised access and deny a second unprivileged account read, write and replacement of
  the database, lock, live sidecars, staging, temporary files, snapshots and evidence from creation to disposal.
  Check logs for leaks. Same-user malicious code and administrators are outside this protection boundary.

### Release evidence and open questions

For each fault point retain the trigger trace, repeated run count, surviving caches, expected and observed
inventories, permissions, diagnostics, restart results and reviewer verdict. Require all rows to pass per
profile. Missing evidence, a privacy leak, lost acknowledgement data or unsafe continuation blocks release.
Repeat affected runs after build, VFS, filesystem or hardware changes.

Still open are witness encoding and crash ordering, evidence location, proof for clearing each history gap,
client exclusion and stronger Windows metadata durability. File-only flushes do not settle it.
Keep unsupported cases blocked pending those decisions. Original recovery needs separate transaction-specific
pairing evidence and review. Game changes also need the [whole-plan safeguards](backup-and-recovery.md)
and [ADR 0009](adr/0009-backup-and-recovery.md), including durable backups and tested interrupted rollback.

## Synthetic probes based on 4156f94c

Run in a private disposable tree with a private temporary directory. Failed fixtures remain there
until scratch disposal. Inspect them before disposal. Use a non-root account with trusted ancestors.

```sh
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_NET_OFFLINE=true
cargo test -p chillmelon-core --test operation_store qualification_ -- --nocapture --test-threads=1
cargo fmt --check
cargo clippy -p chillmelon-core --test operation_store -- -D warnings
uvx --offline pre-commit run --files crates/chillmelon-core/tests/operation_store.rs docs/operation-store-qualification.md
```

Linux 7.0.0-48-generic x86_64, ext4, mapped UID 999, bundled SQLite 3.54.1.
One four-test run gave three passes and one setup failure.

- `qualification_delete_sync_is_connection_local` passed. Two open connections to one file read
  DELETE with FULL (2) and EXTRA (3) respectively. This measures settings only.
- `qualification_lost_reply_requires_fresh_observation` passed ten consecutive focused runs after
  revision on top of 64424f88. A separate writer thread drops the reply channel after explicit
  rollback or commit. The reader sees a disconnect, checks that the writer finished
  successfully with one insert attempt, then uses a fresh read-only connection to decide whether the
  step is present. Only the harness compares that observation with the expected outcome. A second
  read checks stability. The synthetic test saw zero rows after rollback and one after commit,
  with no replay. It does not test production retry logic, process termination or power loss.
- `qualification_sqlite_integrity_misses_older_copy` passed. Read-only open failed without creation
  after moving the newer file aside. Both closed-file versions passed integrity twice. The restored
  copy lacked the step present in the newer file. Neither result establishes authority to retry.
- `qualification_missing_and_restored_history` initially stopped before setup. The root directory
  appeared owned by UID 65534, so the ownership check correctly refused it.

### Missing and restored history in KVM (31 December 2026)

The unchanged test at `b6b2e596` passed once in each guest. Linux ran as UID 1000 on ext4.
Windows 11 Pro ran as LocalSystem on NTFS. That run did not test a standard Windows account.

Both guests rejected a missing database twice without recreating it. Both then accepted
an older copy twice through `validate` and `check_writable`. The older copy lacked step 1
of operation 7. The newer copy still held it. Both copies passed SQLite integrity checks.

**The test passed because it expects stale history to go undetected.** Update that expectation
when freshness checks arrive. A successful validation alone cannot justify a retry.

These are real SQLite operations with synthetic rows and simulated history loss. Reopening connections
does not restart the OS. No child was killed here. Process death leaves kernel caches alive.
These probes did not test the production writer or an independent witness.
A co-restored witness could agree falsely. Witness ordering, retention, client exclusion and platform
barriers remain open. ADR 0023 stays proposed. No profile qualifies.

## KVM guest crash tests (31 December 2026)

**Neither DELETE profile qualifies for sensitive writes or automatic recovery.**
After the host received a success reply, a crash could still undo a write or a rename.

A separate SQLite 3.54.1 harness used synthetic data. The host stopped QEMU at selected
points and inspected fresh clones after restart. It recorded file names before opening
SQLite and checked recovery on copies with their matching journals. Counts below show
how many confirmed changes survived. Each row includes one confirmed rename.

| Guest and file system | Synchronous | Writes kept | Final names kept |
| --- | --- | ---: | ---: |
| Windows 11 Pro 26300.9457, NTFS | FULL | 0/3 | 0/1 |
| Windows 11 Pro 26300.9457, NTFS | EXTRA | 0/3 | 0/1 |
| Linux, ext4 | FULL | 0/3 | 0/1 |
| Linux, ext4 | EXTRA | 3/3 | 0/1 |

Windows ran 35 crashes and two clean controls. Linux repeated those cases and added
six crashes around directory syncs. All four clean controls kept the new state.

- On Linux, EXTRA synced the parent directory after deleting the rollback journal.
  A crash just before that sync brought the journal back and recovery restored the old
  state. Just after the sync, the journal stayed gone and the new state survived.
  Three successful trials do not establish a general guarantee.
- Both platforms reported successful renames. Only the staging name survived each
  confirmed rename. The harness did not separately sync the directory after renaming.
  The earlier SQLite journal sync cannot establish that the later rename will persist.
- All 74 Windows and 81 Linux integrity checks returned `ok`. Five Linux FULL copies
  then failed with `no such table: storage_identity`. Those cases have no second read
  and do not count as successful recovery. The other 38 Linux cases completed both reads.

The host and its caches survived. The guests used different virtual disks and file
systems. These results cannot isolate the operating system as the cause. Qualification
still requires testing the production writer, a separate publication barrier, device
flushes and physical power loss. A clean integrity check alone cannot justify a retry.

## Protected history and disk replay

On 31 December 2026, the unchanged missing-history test passed under standard accounts on both KVM guests
at `72353324`. A separate test-only prototype kept a protected file (the witness) with the store ID, generation,
step and database digest. It synced a pending record before the SQLite change and a complete record after close.
Both guests refused writes twice when only the old database was restored, leaving both files unchanged.
After reaching step 2, both accepted a restored step-0 database and its matching old witness on read.
Agreement cannot prove freshness when both files can roll back together.

Each guest supplied one clean QEMU write trace. Full replay reproduced each final disk byte for byte.
The baseline and cleaned final controls had no pair. The counts below exclude controls and retries.
They cover selected models, including partial and reordered writes between logged flushes.
Each guest read the files after filesystem recovery on a fresh overlay.

| Guest | Models | Accepted | Refused | Accepted steps |
| --- | ---: | --- | ---: | ---: |
| Linux ext4 | 9 | 3 | 6 | 0, 1, 2 |
| Windows NTFS | 6 | 1 | 5 | 2 |

Each guest refused three cases with unconfirmed history. Rollback journals blocked the remaining cases.
At steps 0 and 1, the raw Windows images held complete
112-byte witnesses. After NTFS recovery, each direct read returned 127 zero bytes. The cause is unknown.

These models give no failure rates. The traces lack application acknowledgement timing and hide force unit
access (FUA). Replay assumes logged flushes completed and cannot establish loss of an acknowledged step.
Disk-full and Linux flush faults stopped before enrolment. Witness sync failure and hardware power loss
remain untested. Neither profile qualifies. Automatic recovery stays blocked.
