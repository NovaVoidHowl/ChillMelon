# 0013: Distribution and updates

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon targets Linux and Windows and has separate GUI, CLI and headless service components. Users need distribution
options that suit desktop use and automation without requiring every component to be installed.
CVRMelonAssistant distributes a standalone Windows executable that updates itself.

## Decision

Plan the following distribution targets:

- Linux: an AUR source package, DEB and RPM packages, and an AppImage.
- Windows: standalone executables, without an installer.

Distribute the GUI, CLI and service separately where practical so users can install only the components they need.
Determine the exact package names, shared files and component layout for each format during implementation. Do not
automatically start or enable the service merely because it was installed.

Offer self-update for standalone distributions, including standalone Windows executables. For package-managed
installations, updates must remain under the package manager's control; do not replace package-owned files. The
application may notify users of available updates and direct them to the appropriate update method.

The AUR package should build from a versioned source release using the committed Cargo lockfile and follow the
[Arch Rust packaging guidelines](https://manual.archlinux.page/package-guidelines/rust/). Package dependencies,
licences, desktop integration and the applicable workspace components must be verified against the actual build.

## Alternatives considered

- A single package containing all components: simpler to publish, but forces users to install components they may not
  need.
- Package-manager updates only: avoids a built-in updater, but does not provide an update workflow for standalone
  releases.
- A Windows installer: offers managed installation, but is not the selected distribution model.

## Consequences

- Design and test release builds for each target, including installation and removal, component dependencies, and
  applicable desktop integration. Test AUR builds in a clean Arch environment.
- [ADR 0018](0018-standalone-updates.md) defines standalone update verification, consent and recovery requirements.
  Complete its remaining implementation details before enabling self-update.
- Identify how each build determines its update method. If the installation type is uncertain, do not self-update.
  Update coordination between separately distributed components needs further planning.
- Publish only formats that have been built and validated; document platform and real-game testing in accordance with
  [ADR 0012](0012-testing-and-validation.md).
