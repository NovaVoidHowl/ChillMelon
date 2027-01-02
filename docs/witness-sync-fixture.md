# Witness sync error fixture

Companion to [operation store qualification](operation-store-qualification.md#protected-history-and-disk-replay).

Run `cargo test --locked -p chillmelon-core --test witness_sync`. This smaller model uses separate
temporary directories, a single synthetic step and real SQLite DELETE/EXTRA. It omits the prototype's
identity and digest. The clean path writes and syncs pending, inserts once, commits, closes SQLite,
then writes and syncs complete. The test records each write, successful `File::sync_all`, insert and
commit in order. At either write it can skip the sync and return an error, or report an error after
the real sync succeeds. Both faults model errors. Neither makes the OS fail a flush.

| Reported error | Caller sees | Rows on both opens | Visible witness |
| --- | --- | ---: | --- |
| None | Success | 1 | `complete 1` |
| Pending | Error | 0 | `pending 1` |
| Completion | Error | 1 | `complete 1` |

Pending failure leaves the original database bytes unchanged. Completion failure leaves the commit
intact. Neither path retries. Two fresh read-only opens inspect the row count, step and witness bytes
without the fault flag or trace. The completion error and clean result are indistinguishable from
those observations. A matching record proves neither acknowledgement nor persistence. These opens
share the host cache. They do not test restart, directory durability, power loss or rollback.

These isolated files do not exercise production guards. Any writer would need exclusive operation
locking through close and publication, protected ancestors and files, ownership and link checks,
Windows ACL and reparse checks, sidecar checks and exclusion of other writers. Require independent
test observations to detect co-restores in experiments. The [local policy](adr/0025-local-history.md)
accepts that a matching older pair may escape detection. Stop on uncertainty without replay, re-enrolment
or automatic recovery. This fixture qualifies neither platform.
