# Configuration concurrency validation

This isolated prototype compares YAML protected by a separate OS-backed lock and atomic file replacement with SQLite
transactions in WAL mode. It is not production configuration code and does not select dependencies for ChillMelon.

The tests use temporary directories and separate processes. Eight writers each perform 50 read-modify-write updates
while two readers access the state. They check the final count, observe whether a reader completes while an uncommitted
writer holds the lock or transaction, terminate that writer, and check that its uncommitted change was not applied and
that a subsequent update succeeds. SQLite readers should complete during the held write; cooperating YAML readers wait
for the lock.

Run locally:

```sh
cargo fmt --check
cargo test --locked --test processes -- --nocapture
cargo clippy --locked --all-targets -- -D warnings
```

The elapsed times printed by the tests are not benchmarks. The tests do not establish power-loss durability, behaviour
on network filesystems, correctness for arbitrary user edits, or recovery at every possible failure point. The YAML lock
only coordinates processes that use it; the presence of the lock file does not itself indicate an active operation.
