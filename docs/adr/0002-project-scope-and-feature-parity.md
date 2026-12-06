# 0002: Project scope and feature parity

- Status: Accepted
- Date: 2026-11-29

## Context

CVRMelonAssistant manages ChilloutVR mods and MelonLoader, but its WPF interface is Windows-only. ChillMelon is a
cross-platform Rust desktop application intended to provide an alternative, including for players running the Windows
game through Proton on Linux.

The reference for feature parity is the [Nirv-git CVRMelonAssistant fork](https://github.com/Nirv-git/CVRMelonAssistant),
including its existing user-facing functionality, not just its documented feature list.

## Decision

Aim for feature parity with CVRMelonAssistant. Mod and MelonLoader management are central to the project, including:

- Finding and selecting the game installation.
- Browsing, searching and inspecting the mod catalogue and selecting mods for installation or update.
- Identifying installed mods and their versions, including mods not recognised by the catalogue.
- Installing, updating and removing mods and plugins, including handling broken and retired mods.
- Detecting, installing and removing MelonLoader.

Parity also encompasses the original's other user-facing capabilities, such as themes, language selection, diagnostics,
and application updates. Equivalent user outcomes are the goal; the interface and implementation need not be identical.
The extent of compatibility with existing theme files and the update mechanism remain to be decided.

Linux and Windows are intended targets; support on each platform must be validated rather than assumed. The game,
MelonLoader and mods may still run as Windows software through Proton even when ChillMelon itself runs natively on Linux.

## Alternatives considered

- A minimal Linux-only installer would be simpler to deliver, but would not meet the goal of matching the original.
- Packaging the existing Windows application for Wine would avoid a rewrite, but would not provide a native Linux
  application.

## Consequences

- The original's behaviour must be inventoried and checked against ChillMelon as development progresses. This ADR sets
  the project goal; it does not prescribe a release schedule or imply that parity is already achieved.
- Steam and Proton integration, catalogue access, installed-mod identification, mod states, and installation, backup and
  removal require separate decisions and testing.
- The project must provide safe handling of existing installations and surface errors rather than silently losing data.
- Platform-specific behaviour and distribution requirements, including application updates and Linux packaging, need
  further planning.
