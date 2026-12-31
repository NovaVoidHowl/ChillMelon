# Game-file backup format and destination checks

Proposal for review under [ADR 0009](adr/0009-backup-and-recovery.md) and the
[whole-plan recovery design](backup-and-recovery.md). No runtime change or durability claim.
[ADR 0023](adr/0023-sqlite-durability-and-interrupted-transaction-recovery.md) remains proposed.
Keep sensitive records and game changes disabled. Defer automated recovery of the original database.

## One set per approved plan

Under the selected private root use
`v1/<installation_id>/<operation_id>/<backup_id>/manifest.json` and sibling `payloads/00000000` etc.
Generate IDs locally as lower-case hyphenated UUIDs. Create the set exclusively. Use the zero-based entry
index as eight decimal digits for each raw, uncompressed prior file. Never derive a payload name from game text.
Keep sets independent so pruning one cannot break another. Installation archives and imported records cannot
authorise recovery.

Proposed closed schema for a UTF-8 JSON object without a byte order mark:

| Required fields | Meaning |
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
- A file has `kind` equal to `file`, `size` (unsigned byte count), `sha256` (64 lower-case hexadecimal digits
  over raw bytes) and `attributes`. Even an empty prior file requires a payload. No other state has one.
- A directory has only `kind` equal to `directory` and `attributes`. Track actual object identities, parent
  identities, listings and creation evidence separately in protected step records. A hash cannot prove ownership.
- Propose Linux `attributes` with integer `mode` (permission bits 0 to 511) and Windows with Boolean `read_only`.
  Limit both to current-user ownership and reproducible default group and access controls. Verify these on restore.
  Reject special bits, custom ACLs, extended attributes, alternate streams, special files and any metadata that
  cannot be assessed or reproduced. Timestamps are outside the proposed guarantee. Block workloads needing them.

For example, creating a DLL and replacing an empty DLL have different prior states:

```json
[
  {"kind":"absent"},
  {
    "kind":"file",
    "size":0,
    "sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "attributes":{"mode":420}
  }
]
```

## Validate before trusting a set

Start from the protected operation and guarded roots. Compare physical volume and directory identities with
the snapshots, including the selected installation UUID. Reject stale or missing history. Match the exact
manifest byte length and SHA-256 held outside the set before parsing. This avoids re-encoding ambiguity.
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
   Require exactly the expected set members. Stream each payload through the declared size, require EOF and
   verify its digest. Repeat checks on consumption. Preserve suspect sets without executing or pruning them.

## Destination and space

Read the installation's YAML choice under lock. Default to a dedicated folder alongside game files.
Allow application data or a custom folder. Show the resolved path and report the failing path and check.
Never switch destinations on failure. Exclude the backup namespace from game scans and cleanup. Refuse overlap
with affected trees, other sets, staging or stores through any alias. Bind existing parent identities before
creating missing components privately and recheck the resulting handles.

Require a qualified local volume with stable identity, guarded lookup, private creation, exclusive publication,
checked file and directory persistence and reliable locks. Reject unknown, network and synchronised profiles.
Check Linux ownership and modes or Windows effective DACLs and inheritance through all ancestors. Never repair
permissions without separate consent. Probe create, write, flush, close, reopen, read, rename without replacement
and removal using owned disposable names. A successful probe cannot qualify a storage profile.

Group costs by physical volume. Sum simultaneous allocations rounded up per file, including prior bytes,
manifest bound, temporary copies, directory overhead, downloads, expanded staging, target replacements,
rollback workspace and database and journal growth. Include existing pinned data in used space. Give no credit
for future deletions, compression or sparse storage. Check free allocation units, file slots and caller quotas.
Propose a reserve of the larger of 64 MiB or 10% of required bytes per volume, rounded up. Reject unknown
budgets or insufficient space. Recheck before each phase. Space checks reserve nothing.

## Publication and interruption

Follow [ADR 0022](adr/0022-operation-storage-and-recovery-coordination.md). Acquire installation and shared
resource locks in deterministic order, then YAML, then `operations.lock` for each short database access through
close. Never wait for locks inside a write transaction. Hold resource guards through durable final status.
Recheck approval, closed game, configuration, overlap and identities under lock. External edits remain possible.

1. Durably consume approval and record immutable intent together. Pin the set. Create its private namespace
   on the chosen backup volume and persist parent entries. No game changes yet.
2. Stream originals from guarded handles to exclusive temporary files on that volume. Compare with the approved
   inventory. Flush, close, publish without replacement and persist names. Reopen and verify bytes and attributes
   against source evidence. Store game attributes in the manifest while keeping payload permissions private.
3. Persist the manifest temporary file and record its exact length and digest in the protected intent.
   Publish the manifest last by same-volume no-replace rename. Persist its directory. Reopen and validate the
   entire set and recheck live sources. Only a durable verified-state commit and clean close permit the next phase.
4. For each future change or inverse, record intent first. Copy verified bytes to staging on the target volume,
   persist and verify there, then publish conditionally against the expected object or absence. Persist contents
   and names before verifying and committing progress. Refuse unsupported conditional writes. A cross-volume
   move needs separate copy and removal steps with both prior states protected. Never rename across volumes.

There is no atomic commit across volumes. A missing manifest, orphan set, detached volume, failed flush or
uncertain commit leaves evidence pinned for review. Stop on uncertainty. A visible manifest alone grants nothing.
After acquiring the installation lock, inspect unfinished work against the store and live inventory. Block
affected changes, preserve fragments in place and offer reviewed recovery. Never replay automatically.

## Restore and retention

On known apply failure stop forward work and attempt safe inverses across the whole plan in reverse dependency
order. Restore only over proven unchanged operation results or proven operation-caused absence. Remove only
proven creations, directories last and only if empty. Report failure even after verified rollback. Preserve
unresolved paths and block dependent changes.

For voluntary restore pin a retained source for the same installation and root. Preview additions, replacements
and deletions against saved results. Treat newer edits, missing expected objects, changed attributes, uncertain
ownership and unrelated occupants as conflicts. Leave them untouched and require a fresh preview after resolution.
Require approval, game closure, renewed validation and a new plan with its own backup of current state.

Commit success and eligibility together after whole-plan verification. Keep the newest five complete recoverable
successful sets per installation by default, ordered by committed completion sequence. Honour the installation's
configured maximum. Under the same locks prune oldest eligible excess first. Recheck references and ownership.
Never prune pinned, failed, incomplete, uncertain or recovery-required evidence under space pressure or on result
expiry. Record cleanup intent before deleting owned members, verify absence and commit completion. Report cleanup
errors separately. Preserve remnants for reconciliation. Failed sets need separate disposition.

## Review choices and test-first work

1. Review encoding, digest, bounds, attribute fidelity and timestamp needs. Start with golden round trips and
   malformed fixtures before the codec. Try duplicate escaped keys, future versions, huge counts, truncated
   JSON, absent versus empty, missing or extra payloads, swapped sets and a forged manifest with recomputed hashes.
2. Settle root identity, lock lifetime, quota margins and supported profiles. Test the destination checker in
   temporary Linux and Windows trees with traversal, device names, case aliases, link swaps, hostile ACLs,
   shared roots, competing processes, quota exhaustion and unplugged media. Assert no writes outside owned probes.
3. Build a fixture-only publisher after defining store and lock contracts. Inject short writes, close and sync
   failures and process death either side of each publication and commit. Restart twice. Check independent
   inventories, no premature readiness, no replay and preservation of incomplete sets on mixed volumes.
4. Decide conditional replacement, evidence for resolving conflicts, retention bounds and failed-set disposal.
   Test edited targets, move failure, rollback interruption, pinned restores and interrupted pruning before
   implementing each workflow. Verify unrelated files survive and uncertain outcomes stay blocked.
5. Separately qualify SQLite, backup and target persistence on disposable systems under abrupt storage loss.
   Record filesystem, device, cache and OS details. Process kills and this design cannot establish durability.
   Keep every unqualified path disabled.
