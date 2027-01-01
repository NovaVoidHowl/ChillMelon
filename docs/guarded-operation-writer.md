# Guarded operation writer

The private writer compiles on Linux and Windows. Only unit tests can construct it in a new temporary home.
It has no entry point in a normal build. It cannot enrol an existing database.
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

The in-memory copy is a test oracle. It is lost on restart. A matching restored pair cannot
establish freshness. There is no reopen, replay or recovery path. External clients must stay
closed. The fixture makes no power-loss or device durability claim. Live use remains
blocked by the [qualification requirements](operation-store-qualification.md).

The test constructor, sync fault flags and observer are absent from normal builds.
The observer runs after dirty pages flush before commit, then immediately after commit.
A sync fault returns an error after the real file sync. It does not simulate physical loss.
The exact byte comparison covers the schema created by this fixture. Only fresh test setup
creates the table under the storage lock. No migration is defined for user databases.
The test directory permits only the known configuration, lock, database and witness names.
Any uncertain outcome or failure after pending publication ends the session.
