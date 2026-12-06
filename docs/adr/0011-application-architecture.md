# 0011: Application architecture

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon needs an Iced desktop interface, a command-line interface for automation and an independently running
headless service API. All three must use the same mod-management behaviour and safety rules, including reviewed plans
and recovery of interrupted operations.

## Decision

Organise the application as a Cargo workspace with separate core and frontend crates. The core owns game discovery,
catalogue and installed-mod state, planning and execution of changes, backups and recovery. It must not depend on Iced
or require a running UI. Keep platform-specific integrations isolated behind core interfaces.

Build separate GUI and CLI executables that use the shared core. The Iced GUI handles presentation and interactive
approval; the CLI provides an interface suitable for automation. Support a separately started headless service that
also uses the core and can run without the GUI.

The service API is local-only initially. Design its boundary so remote access can be considered later, but do not
enable or assume remote access. The transport, local access controls, authentication and API protocol require a
separate security and interface decision before implementation.

All frontends must use the same core safeguards. In particular, expose the plan and explicit approval steps to CLI and
API clients rather than bypassing them. Apply the same installation, removal, backup and recovery rules regardless of
the caller. Report errors and operation outcomes through each interface.

Coordinate concurrent operations across frontends and service instances so they cannot make conflicting changes to the
same installation. Interrupted operations must be detected and handled as described in
[ADR 0009](0009-backup-and-recovery.md), regardless of which frontend started them.

## Alternatives considered

- One package with separate modules: simpler initially, but does not provide the desired crate boundaries for a CLI and
  service.
- One combined GUI and CLI executable: shares code, but does not provide the requested separate executables.
- Independent implementations for each interface: risks inconsistent safety behaviour and duplicated maintenance.

## Consequences

- The workspace will produce multiple executables, not a single combined binary. The core is shared as a Rust library,
  not a separate service that the GUI or CLI must depend on at runtime.
- Define and test core behaviour independently of the UI, including operations initiated by different frontends.
- [ADR 0017](0017-command-line-interface.md) defines CLI output, exit statuses and approval semantics. Specify the
  remaining command syntax and schemas before implementation.
- Define service lifecycle, local access controls, protocol, approval semantics and cross-process coordination in
  further decisions. Remote access is out of scope until explicitly designed and reviewed.
