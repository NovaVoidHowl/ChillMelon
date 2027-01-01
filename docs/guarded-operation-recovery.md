# Guarded operation recovery tests

Run the baseline from the repository root:

```sh
cargo test --locked -p chillmelon-core --test operation_store repeated_preflight
```

Each case starts with a fresh private home. The existing SQLite child flushes a synthetic
identity to the main file and waits on a pipe. The parent kills it before any application
reply. Two fresh store handles each run validation and writable preflight in order.

| Kill point | Expected refusal | Evidence after each check |
| --- | --- | --- |
| Before commit | Sidecar present | Main and journal bytes unchanged |
| After commit | Invalid identity | Main bytes unchanged, journal absent |

The second case deliberately commits an invalid identity. A missing reply cannot tell
the caller which case occurred. Neither check may repair or replay the write.
The separate hot-journal test exercises rollback on a disposable copy only.

These controls use the existing raw SQLite child, with DELETE and FULL.

## Combined Windows and Linux tests

Use the [writer fixture](https://github.com/NovaVoidHowl/ChillMelon/pull/50) on each native OS.
Neither branch depends on the other to build. The recovery module is dormant on the
baseline. In a disposable checkout with both commits fetched, set `WRITER` and `RECOVERY`
to the full reviewed commit IDs. Use the real writer and add only the companion module
and its declaration to that checkout. Do not commit the local declaration.

```sh
git switch --detach "$WRITER"
git restore --source="$RECOVERY" -- crates/chillmelon-core/src/operation_store/writer/recovery.rs crates/chillmelon-core/tests/support/crash.rs crates/chillmelon-core/tests/operation_store.rs
printf '\n#[cfg(test)]\nmod recovery;\n' >> crates/chillmelon-core/src/operation_store/writer.rs
cargo test --locked -j1 -p chillmelon-core --lib operation_store::writer::recovery -- --test-threads=1
cargo test --locked -j1 -p chillmelon-core --test operation_store -- --test-threads=1
```

Expect three companion passes and one ignored child run by its parent.
After #50 lands, update #49 from the base. Before merging #49, commit the same
`#[cfg(test)] mod recovery;` declaration beside `mod fixture;` in the writer.
Verify the three named tests on both systems. Zero tests means the module is dormant.
Use a private temporary root under trusted ancestors. The child commits one prior row.
The child inherits TMP and TEMP on Windows and TMPDIR on Linux from the parent fixture.
The parent waits up to 30 seconds for the pipe barrier, then kills the child.
It checks for exit for up to ten seconds before reacquiring the storage lock.
The lock drops before the parent removes the temporary tree.

| Stop | Expected observation |
| --- | --- |
| Flushed before commit | Two rows in the isolated main file. One after rollback on a copy. Pending witness. |
| Committed before close | Two rows, no journal, pending witness. |
| Completed before reply | Two rows, no journal, complete witness, no reply. |

Two fresh read-only connections check the exact plan and operation pairs. They cannot
authorise work. The fault cases also challenge the failed session with a distinct request.
The duplicate controls repeat a pair, reuse a plan and reuse an operation separately.
Each clean refusal must preserve both files byte for byte and allow a distinct append.
The writer checks both IDs before publishing pending. Only a clean rollback, close and sidecar
check restore the previous authority. An uncertain write must still block the next request.
No case re-enrols the store or resumes a failed operation.

Process death leaves host caches alive. These tests cannot establish power-loss durability,
history freshness or safe automatic recovery. See [qualification](operation-store-qualification.md)
and the [witness sync fixture](witness-sync-fixture.md).
