# 0024: Shared catalogue cache

- Status: Accepted
- Date: 2026-12-28
- [ADR 0029](0029-recovery-and-external-edits.md) adds offline matching of external edits from trusted
  cached hashes. Cache selection, stale flags and restrictions on game changes remain unchanged.

## Context

The catalogue describes mods independently of any game. Repeating its path invites divergent snapshots.
This extends ADRs 0005, 0017 and 0021 and supersedes none.

## Decision

Core resolves one directory for all frontends and installations per user on Linux and Windows.
Use an explicit command path first, then the optional absolute `catalogue_cache_directory` in version 1 YAML,
then `.chillmelon/cache/catalogue` under the home directory. Absent settings need no setup. Fail on invalid
settings when needed. Keep explicit game or saved name selection separate from cache selection.

## Alternatives considered

Per-game caches duplicate downloads. A working-directory default changes with the caller and risks game writes.

## Consequences

Only refresh populates the cache. Keep offline results stale and flags unknown. Retain legacy paths without
moving data. Use a trusted dedicated directory outside games. Local path checks cannot prevent concurrent
replacement. Older strict configuration readers need the optional key removed.

For offline reads take the shared settings lock when present. Before its first creation, read a single
snapshot without creating a lock file. Atomic replacement ensures a complete old or new version, but a
concurrent setup may only become visible on the next command.
