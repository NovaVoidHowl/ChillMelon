# Guarded operation writer

The private writer compiles on Linux and Windows. Only unit tests can create or reopen synthetic stores.
It has no entry point in a normal build. It cannot enrol an existing user database.
Run `cargo test --locked -p chillmelon-core --lib operation_store::writer` with trusted ancestors.

Each synthetic plan ID can consume one operation ID. The test table exists only in the fixture.
The public version 1 bootstrap and existing stores remain unchanged.
Under the storage lock, check the exact previous database bytes and witness against the
writer's in-memory copy. Sync pending before inserting, commit with DELETE and EXTRA, check
SQLite close and sync the database before syncing completion.
Linux also syncs the directory and returns `FilesAndDirectory`.
Windows returns `FilesOnly`. It checks file flushes and closes, with no directory
sync guarantee for journal deletion, file names or other metadata. A caller needing
directory durability cannot treat this result as sufficient. No flush failure is ignored.
The Windows fixture pins the database and witness against deletion and checks volume
and file IDs on reopened handles. Files inherit the protected directory ACL.
Check both IDs inside the exclusive transaction before publishing pending. A known duplicate
leaves the witness untouched. Only a clean rollback and close permit a new, distinct request.
A visible completion after a sync error does not prove success.

## Restart and guided recovery

Only fresh setup creates an empty record table and its protected witness. A checkpoint
contains the exact bytes of `acknowledged v1\n` followed by the full SQLite image.
This deliberately duplicates a small synthetic database. It covers earlier rows, schema
and page changes even when the last IDs match. It is never used to restore the database.

Pending precedes insertion. Complete means the writer finished, but the reply could have
been lost. Only after receiving success can the test caller explicitly acknowledge the
session. This rechecks both live copies under the lock, publishes a checkpoint using the
same sync rules and retires the writer. Dropping a writer never acknowledges anything.
An error during acknowledgement ends the session. A fully visible checkpoint cannot prove
that its final sync succeeded or that the acknowledgement call returned.

On reopen, hold the storage lock, check private files and refuse sidecars before SQLite
access. Require the checkpoint to match the entire database. Validate the rollback header,
identity, integrity and record schema read-only. Every append takes the lock again and
compares both files with the live snapshot before opening for writing. Neither validation
nor writable preflight grants authority. Never upgrade older witnesses on sight.

If the store error blocks reopening, stop writes. Keep the database, witness and any
journal, WAL or shared-memory files together. Close external clients. Get manual help to
compare the last request and result with independent logs and backups. Do not retry,
reset, delete files or copy one side over the other. There is no automatic repair.

Restoring a matching old pair can pass after restart. No independent freshness source
exists. The live writer still rejects a rollback against its in-memory copy.
The fixture makes no power-loss or device durability claim. Live use remains
blocked by the [qualification requirements](operation-store-qualification.md).

The test constructor, sync fault flags and observer are absent from normal builds.
The observer runs after dirty pages flush before commit, then immediately after commit.
A sync fault returns an error after the real file sync. It does not simulate physical loss.
The exact byte comparison covers the schema created by this fixture. Only fresh test setup
creates the table under the storage lock. No migration is defined for user databases.
The test directory permits only the known configuration, lock, database and witness names.
Any uncertain outcome or failure after pending publication ends the session.
