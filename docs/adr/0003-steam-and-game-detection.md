# 0003: Steam and game detection

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon needs to find ChilloutVR installations on Linux and Windows, including games stored in additional Steam
libraries. Steam can be installed in different locations, and users may have more than one game installation.

The original CVRMelonAssistant searches Steam libraries for ChilloutVR's Steam app ID, `661130`, and also provides manual
directory selection. [Resolute](https://github.com/Gawdl3y/Resolute), examined as a conceptual reference, uses the
[`steamlocate`](https://docs.rs/steamlocate/) Rust crate to locate Steam and a game by app ID.

## Decision

Use `steamlocate` to discover Steam installations and their libraries, then look for ChilloutVR using app ID `661130`.
Use Steam's installation metadata to resolve the game directory rather than assuming a fixed library or directory name.
Enumerate the available installations and libraries rather than stopping at the first match.

Validate discovered and manually selected directories as ChilloutVR installations before using them. At a minimum, check
for `ChilloutVR.exe` and the `ChilloutVR_Data` directory. Do not modify the installation during discovery.

If multiple distinct valid installations are found, ask the user to choose one. Remember the selection, revalidate it
when used, and provide a UI option to switch installations at any time. Avoid presenting duplicate paths for the same
installation. Allow manual directory selection even when automatic discovery succeeds, and offer it when discovery
fails or the saved location is no longer valid.

Distinguish a game not being found from errors such as unreadable or malformed Steam metadata, and report errors rather
than silently treating them as successful discovery.

## Alternatives considered

- Implement Steam discovery and metadata parsing ourselves: avoids a direct dependency, but adds platform-specific
  discovery and parser maintenance.
- Require manual selection only: simpler, but loses the automatic detection available in the original assistant.
- Use the Steamworks API: not needed for this discovery approach and adds an integration requirement.

## Consequences

- [ADR 0021](0021-configuration-and-operation-storage.md) defines saved installation IDs, names and configuration
  storage; discovery itself does not automatically add an installation.
- `steamlocate` is an explicit exception to the preference for minimising dependencies: it provides cross-platform
  discovery and Steam library handling. It is MIT-licensed; its licence notice and the licences of its dependencies
  must be accounted for when distributing ChillMelon.
- Test detection with temporary fixtures, including multiple libraries and installations, duplicate paths, missing or
  malformed metadata, invalid saved paths and manual selection. Validate native and packaged Steam layouts, including
  Flatpak where supported, on actual target platforms.
- Discovery identifies the game directory, not necessarily its active Proton prefix or compatibility configuration.
  Proton-specific setup and changes to Steam configuration are separate decisions.
- CVRMelonAssistant also has Oculus discovery; maintaining parity for non-Steam installations remains to be planned.
