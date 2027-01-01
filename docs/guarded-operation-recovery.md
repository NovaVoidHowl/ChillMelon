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

## Windows and Linux writer tests

The default workspace tests run all six recovery cases against the real writer
on Linux and Windows. Only test builds include the recovery module.
To run just the recovery cases and the operation store integration suite, use

```sh
cargo test --locked -j1 -p chillmelon-core --lib operation_store::writer::recovery -- --test-threads=1
cargo test --locked -j1 -p chillmelon-core --test operation_store -- --test-threads=1
```

Expect six passes in the first command. Only the child helper is ignored.
Its parent starts it separately.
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
| Explicitly acknowledged | Two rows and a matching checkpoint. Duplicate refused. Distinct append succeeds. |

The first three stops block reopening, including the lost reply. A fresh child checks
each refusal. Two local reopen attempts challenge the guard with a distinct request.
The parent compares the complete file inventory and bytes after each check.
Other cases restore just one file, alter an earlier row, remove the lock or history,
damage either file and pair an invalid schema with matching bytes. A live writer refuses
a matching rollback that a fresh writer cannot detect. See the
[restart rules](guarded-operation-writer.md#restart-and-guided-recovery).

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
