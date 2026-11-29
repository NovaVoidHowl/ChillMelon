# 0012: Testing and validation

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon manages user files on Linux and Windows through a shared core, GUI, CLI and headless service. Automated tests
need to check behaviour without depending on a user's game installation, live services or an interactive desktop.
Real Steam and game environments still require separate validation.

## Decision

Run automated workspace checks on both Linux and Windows for pull requests and require both platforms to pass before
merging. Use GitHub-hosted runners for the platform jobs. Include formatting, Clippy, builds and relevant tests as the
workspace and its components are implemented; do not treat an unimplemented or skipped check as a pass.

Test core behaviour independently of the GUI. Use isolated temporary directories and controlled fixtures for Steam
metadata, mod DLLs, catalogue responses, game files and backups. Tests must not require a real game installation or
live network services. Ensure fixtures can be legally distributed with the project.

Test the interfaces as well as the core: verify CLI output and exit statuses, service requests and responses, and GUI
state and approval behaviour as their interfaces are implemented. Where a graphical environment is needed, use an
appropriate test environment or document what remains for manual validation.

Exercise failure and recovery paths, including interrupted operations, failed rollback, unsafe paths and concurrent
operations against one installation. Include platform-specific cases where filesystem or process behaviour differs.

Before a release, manually validate the real game and Steam/Proton workflows on platforms available to the maintainers.
Document what was tested and clearly report untested platforms and workflows; automated fixture tests alone do not
establish real-game compatibility.

## Alternatives considered

- Require Linux CI only: reduces initial effort, but leaves Windows-specific regressions unchecked.
- Test against live services and real installations in CI: provides realistic integration coverage, but is unreliable
  and risks modifying user data.
- Require manual real-game testing on every platform for each release: provides stronger assurance, but may block
  releases when a platform is unavailable.

## Consequences

- Configure CI and repository merge rules when the workspace exists; both platforms must run the applicable checks.
- Use representative, redistributable fixtures and failure injection. Expand coverage as new formats and behaviours
  are discovered.
- Record release validation results honestly, including any checks that could not be performed.
