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

These controls use the existing raw SQLite child, with DELETE and FULL. Testing a valid
guarded operation requires the writer branch and deterministic barriers inside its real
transaction and before reply. No writer implementation is included here.

Process death leaves host caches alive. These tests cannot establish power-loss durability,
history freshness or safe automatic recovery. See [qualification](operation-store-qualification.md)
and the [witness sync fixture](witness-sync-fixture.md).
