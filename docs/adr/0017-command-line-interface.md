# 0017: Command-line interface

- Status: Accepted
- Date: 2026-11-29

## Context

[ADR 0011](0011-application-architecture.md) calls for a separate CLI using the shared core, both for interactive
users and automation. File-changing commands must preserve the same reviewed-plan, concurrency and recovery
safeguards as the GUI and local service.

## Decision

Provide a standalone CLI that uses the shared core directly and does not require the service to be running. Use grouped
subcommands, including installation discovery, mod listing, plan creation, plan inspection and plan application.
Also provide commands to inspect backups, recovery state and operations. Choose the executable name and final command
syntax before implementation.

Require an explicit installation for commands targeting an installation; do not silently use a saved selection.
Discovery does not require a target. A plan inspection or application may instead identify the target by its plan ID,
which is bound to the installation; display the target in the plan so it can be reviewed.

Support both separate plan and apply commands and an interactive workflow that displays the plan and requests
confirmation before applying it. Applying a specific, previously reviewed plan by ID is an explicit approval.
Creating a plan alone does not approve it. Do not silently approve file changes.

Share saved plans between the GUI, CLI and service for the same user. A plan created by one frontend can be inspected
and applied by another. All frontends must use the same immutable plan contents, target, configurable expiry and
revalidation rules, and the same single-use and retry protections described in
[ADR 0015](0015-local-service-api-contract.md). Shared storage must protect plans and operation records, including
their potentially sensitive paths, and coordinate concurrent processes.

Automatically avoid prompts when there is no interactive terminal, and provide `--non-interactive` for scripts that
do have one. When a required choice or confirmation is missing, report an error rather than hanging or choosing
silently. A non-interactive caller may explicitly apply a previously reviewed plan by ID.

Apply operations run in the foreground initially. Wait for the final outcome before returning; do not report an
accepted operation as successful. If an operation is interrupted, preserve the durable records and recovery behaviour
required by [ADR 0009](0009-backup-and-recovery.md). Background CLI execution is deferred; the service's asynchronous
API remains available independently.

Use human-readable output by default, with an explicit JSON option. In JSON mode, emit one result object on stdout,
including on failure; send progress and diagnostics to stderr so they do not corrupt the JSON. Use a versioned
envelope: `{"schema_version": 1, "ok": true, "data": ...}` on success and
`{"schema_version": 1, "ok": false, "error": ...}` on failure. Errors include a stable code and readable message.
Document the schemas and compatibility rules, including safe handling of unknown fields and states.

Use these stable exit statuses:

| Status | Meaning |
| --- | --- |
| 0 | Success. |
| 1 | Other error. |
| 2 | Invalid input. |
| 3 | Stale plan or conflict. |
| 4 | Operation failed. |
| 5 | Recovery required. |
| 6 | User declined. |

When recovery is required, use status 5 rather than reporting a general operation failure. Report rollback outcomes
and recovery requirements in the result. A forcibly terminated process cannot guarantee a final result or exit
status; subsequent inspection must expose its durable recovery state.

## Alternatives considered

- Requiring the local service for CLI commands: makes asynchronous use convenient, but prevents standalone CLI use.
- Automatically selecting a saved installation: convenient, but less explicit for automation targeting game files.
- Human-readable output only: easier to start with, but fragile for scripts that would need to parse prose.
- Background execution initially: useful for long-running work, but requires a separate process and result tracking.
- Frontend-specific plans: simpler storage boundaries, but prevents reviewing and applying the same plan across tools.

## Consequences

- [ADR 0021](0021-configuration-and-operation-storage.md) selects YAML configuration and SQLite operation storage;
  saved GUI selection does not change the explicit CLI target requirement.
- Design and test the shared per-user plan and operation storage, permissions, expiry, cleanup and cross-process
  coordination. Retain recovery records independently of ordinary plan and result cleanup.
- Specify the final command syntax, action parameters, JSON schemas, stable error codes and precedence for other
  overlapping failures before implementation. Define interrupted-operation recovery commands separately.
- Test interactive and non-interactive use, explicit target selection, cross-frontend plan application, stale and
  duplicate plans, JSON output, exit statuses, interruptions and rollback failures on Linux and Windows.
