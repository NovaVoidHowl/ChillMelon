# Game-file backup format and destination checks

[ADR 0028](adr/0028-backup-archives.md) sets policy for [whole-plan recovery](backup-and-recovery.md).
The engineering steps below need implementation and qualification. Sensitive records, game changes and
automatic recovery of the original database remain disabled.

## One set per approved plan

Use one independently verifiable ZIP per plan with a custom extension still to be chosen. Bind its identity
and inventory to protected intent. Keep it separate from the installation export in
[ADR 0021](adr/0021-configuration-and-operation-storage.md). Imported records never authorise recovery.

The [existing Python fixtures](../tests/backup-manifest.md) model loose indexed payloads, JSON, SHA-256
and numeric Linux modes. They do not define a ZIP codec. The following inventory is a design sketch.
The exact schema, encoding, member names, version, bounds, compression and large-file support remain open.

| Example fields | Meaning |
| --- | --- |
| `format`, `version` | Literal `chillmelon-game-backup` and integer 1 |
| `installation_id`, `operation_id`, `backup_id`, `plan_id` | Exact UUIDs from the protected intent |
| `game_root_id`, `destination_id`, `config_revision` | Opaque UUID references to immutable store snapshots |
| `profile` | Attribute rules for the game tree, `linux-v1` or `windows-v1` |
| `entries` | Non-empty array in approved inventory order |
| `steps` | Ordered array of changes, including intermediate move states |

Each entry has `path`, `before` and `after`. A step has `entry` (index), `action` (create, replace, remove,
mkdir or rmdir) and `result` (state). Replay only in memory from the prior inventory. Require legal transitions,
parent ordering, exact agreement with the protected plan and the stated final inventory. Include both ends of
moves, every affected loader and mod file, and all descendants and empty directories for approved folder cleanup.
Exclude untouched files. Reject duplicate targets, file ancestors, unplanned effects and changed listings.

- Absence is exactly `{"kind":"absent"}`. Only confirmed non-existence counts. Access errors stop preparation.
- Record size, per-file SHA-512 over uncompressed contents and required flags. Even an empty prior file
  requires a payload. Only prior regular files have payloads.
- A directory has only `kind` equal to `directory` and `attributes`. Track actual object identities, parent
  identities, listings and creation evidence separately in protected step records. A hash cannot prove ownership.
- Preserve contents, relative paths, Linux executable flags and Windows read-only flags. Restore with safe
  permission defaults. Exclude timestamps. Reject workloads requiring unsupported metadata. Do not copy
  arbitrary permission bits, ACLs, extended attributes or alternate streams from an archive.

## Validate before trusting a set

Start from the protected operation and guarded roots. Compare physical volume and directory identities with
the snapshots, including the selected installation UUID. Reject stale or missing history. Check the exact
manifest length and digest against protected evidence before parsing. Its binding scheme remains open.
Neither a self-consistent set nor a digest authenticates its source.

1. Bound reads before allocation. Trial limits are 16 MiB of JSON, depth 12, 50,000 entries, 200,000 steps
   and 4,096 UTF-8 bytes per path. Reject duplicate decoded keys, unknown fields or versions, invalid Unicode,
   trailing data, non-integer numbers, negative values and overflow in unsigned 64-bit counts, offsets or sums.
2. Accept only non-empty slash-separated relative paths beneath the bound game root. Reject empty, dot and
   parent components, backslashes, drive and UNC prefixes, colons, controls, device names, trailing dots or
   spaces and platform-invalid names. Enforce native length limits. Reject aliases under actual filesystem
   case, short-name and normalisation rules. Never rewrite ambiguous input.
3. Walk from held directory handles without following links. Refuse symlinks, junctions, reparse points,
   multiply linked files, unexpected mount crossings and identity swaps throughout both trees. Recheck at use.
   Require exactly the expected ZIP members. Reject duplicate or aliased names, links, conflicting headers,
   unsupported features and expansion beyond limits. Stream each payload to the declared size, require EOF
   and verify SHA-512 on backup and restore. Preserve suspect archives without executing or pruning them.

## Destination and space

Read the installation's YAML choice under lock. Default to a dedicated folder alongside game files.
Allow application data or a custom folder. Show the resolved path and report the failing path and check.
Never switch destinations on failure. Exclude the backup namespace from game scans and cleanup. Refuse overlap
with affected trees, other sets, staging or stores through any alias. Bind existing parent identities before
creating missing components privately and recheck the resulting handles.

Accept writable destinations only after safe lookup, access, verification, file size and persistence checks.
Check the largest archive, temporary file and restored member against actual volume and format limits.
Exported copies may go anywhere writable. They do not relax the checks for operational use. The stricter
[protected store requirements](adr/0026-store-durability.md) apply to the database and witness.
Check Linux ownership and modes or Windows effective DACLs and inheritance through all ancestors. Never repair
permissions without separate consent. Probe create, write, flush, close, reopen, read, rename without replacement
and removal using owned disposable names. A successful probe cannot qualify a storage profile.

Group costs by physical volume. Sum simultaneous allocations rounded up per file, including prior bytes,
manifest bound, temporary copies, directory overhead, downloads, expanded staging, target replacements,
rollback workspace and database and journal growth. Include existing pinned data in used space. Give no credit
for future deletions, compression or sparse storage. Check free allocation units, file slots and caller quotas.
For each volume require peak additional allocation plus max(64 MiB, 10% of that peak), rounded up.
Include ZIP overhead. Warn on low space. Block unknown budgets and reserve breaches. Recheck before each
phase. Space checks reserve nothing.

## Publication and interruption

Follow [ADR 0022](adr/0022-operation-storage-and-recovery-coordination.md). Acquire installation and shared
resource locks in deterministic order, then YAML, then `operations.lock` for each short database access through
close. Never wait for locks inside a write transaction. Hold resource guards through durable final status.
Recheck approval, closed game, configuration, overlap and identities under lock. External edits remain possible.

1. Durably consume approval and record immutable intent together. Pin the set. Create its private namespace
   on the chosen backup volume and persist parent entries. No game changes yet.
2. Stream originals from guarded handles into a private temporary ZIP on the backup volume. Compare with
   the approved inventory. Include the manifest. Bind its digest and length to the protected record.
3. Finish the archive, flush and close. Publish without replacement on the same volume and persist its name.
   Reopen the completed ZIP. Check every member and SHA-512 against the protected inventory and recheck live
   sources. Require a durable verified-state commit and clean close before changing game files.
4. For each future change or inverse, record intent first. Copy verified bytes to staging on the target volume,
   persist and verify there, then publish conditionally against the expected object or absence. Persist contents
   and names before verifying and committing progress. Refuse unsupported conditional writes. A cross-volume
   move needs separate copy and removal steps with both prior states protected. Never rename across volumes.

There is no atomic commit across volumes. A missing manifest, orphan archive, detached volume, failed flush
or uncertain commit stops work. Preserve unresolved evidence. A visible archive alone grants nothing.
Inspect unfinished work under the [ordered locks](resource-identity-and-locking.md). Block affected changes,
offer reviewed recovery and never replay automatically.

## Restore and retention

On known apply failure stop forward work and attempt safe inverses across the whole plan in reverse dependency
order. Restore only over proven unchanged operation results or proven operation-caused absence. Remove only
proven creations, directories last and only if empty. Report failure even after verified rollback. Preserve
unresolved paths and block dependent changes.

For voluntary restore pin a retained source for the same installation and root. Preview additions, replacements
and deletions against saved results. Treat newer edits, missing expected objects, changed attributes, uncertain
ownership and unrelated occupants as conflicts. Leave them untouched and require a fresh preview after resolution.
Require approval, game closure, renewed validation and a new plan with its own backup of current state.

Follow [ADR 0030](adr/0030-retention.md). Keep three successful-plan backups per installation by default.
Exclude failed or incomplete archives immediately and delete safely identified disposable artefacts promptly.
Preserve verified backups of failed operations through resolution. Protect indefinite pins and unresolved
evidence. Recheck ownership and references under lock. Record deletion intent, verify absence and record
completion. Report cleanup errors separately.

## Remaining design and test work

1. Specify ZIP features, encoding and bounds. Start with SHA-512 round trips and
   malformed fixtures before the codec. Try duplicate escaped keys, future versions, huge counts, truncated
   JSON, absent versus empty, missing or extra payloads, swapped sets and a forged manifest with recomputed hashes.
2. Test root identity, actual file limits, quotas and reserve boundaries. Exercise the destination checker in
   temporary Linux and Windows trees with traversal, device names, case aliases, link swaps, hostile ACLs,
   shared roots, competing processes, quota exhaustion and unplugged media. Assert no writes outside owned probes.
3. Build a fixture-only publisher after defining store and lock contracts. Inject short writes, close and sync
   failures and process death either side of each publication and commit. Restart twice. Check independent
   inventories, no premature readiness, no replay and correct evidence classification on mixed volumes.
4. Specify conditional replacement, conflict evidence and safe disposal checks.
   Test edited targets, move failure, rollback interruption, pinned restores and interrupted pruning before
   implementing each workflow. Verify unrelated files survive and uncertain outcomes stay blocked.
5. Separately qualify SQLite, backup and target persistence on disposable systems under abrupt storage loss.
   Record filesystem, device, cache and OS details. Process kills and this design cannot establish durability.
   Keep every unqualified path disabled.
