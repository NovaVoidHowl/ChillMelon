# Windows ACL validation experiment

This isolated, Windows-only experiment investigates a possible restricted directory ACL and its inheritance by
SQLite files. It does not modify ChillMelon or establish a production security policy.

On a Windows runner, the script checks that a protected directory allows only the current user, SYSTEM and
Administrators, rejects an explicitly permissive ACL and inherited permissions, and leaves an existing database
untouched when its preflight rejects the directory. It holds uncommitted SQLite writes open in both rollback-journal
and WAL modes and inspects the database, journal, WAL and shared-memory file ACLs. It then adds an Everyone read rule
to a sidecar to check that the verifier rejects it.

The experiment requires the protected directory to be owned by the current user. For SQLite files it records the
owner and tests a provisional policy allowing either the current user or the built-in Administrators group, because
an elevated process can create files with Administrators as their owner. It rejects other owners. This is a test
assumption, not an accepted production policy; ownership and actual access still need further investigation.

Run in this directory with PowerShell 7 and Rust:

```powershell
cargo test --locked
./validate.ps1
```

All data is synthetic and confined to a temporary directory. These tests inspect ACL entries, not effective access
using a separate user account or restricted token. Passing them does not establish resistance to replacement races,
cover every Windows filesystem or identity configuration, test interruption and power loss, or authorise storing
sensitive data. Production code still needs its own implementation, threat model and platform-specific tests.
