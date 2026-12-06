# 0008: Mod and MelonLoader installation

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon must install and update catalogue mods and manage MelonLoader for the selected ChilloutVR installation.
CVRMelonAssistant downloads selected mods into `Mods` or `Plugins`, and installs the latest stable MelonLoader when it
is missing. The [MelonLoader guide](https://melonwiki.xyz/#/gettingstarted) notes that the appropriate loader version
depends on the game.

An installation can fail during download or while writing files. Existing mods and unrelated files must not be lost,
and catalogue information must be fresh enough to make installation decisions.

## Decision

Build an installation plan for the selected game directory and show it to the user before making changes. The plan
identifies the requested mods and versions, destination installation, any proposed required mods and any MelonLoader
installation. Apply the plan only after approval.

If MelonLoader is missing, offer to include it in the same plan. Default to the latest stable release, but let the user
choose another stable version and warn when compatibility is uncertain. Do not silently replace an existing loader or
claim that the latest stable version is guaranteed compatible.

When requirements for selected mods can be reliably identified, include the required mods in the plan for approval.
Show unresolved or uncertain requirements rather than assuming they are satisfied. Compatibility rules and the policy
for proceeding with unresolved requirements require further investigation.

Use the fresh CVR Modding Group catalogue for catalogue-based installs and updates. Respect the read-only cache,
identification and state-transition restrictions in [ADR 0005](0005-mod-catalogue.md),
[ADR 0006](0006-installed-mod-identification.md) and [ADR 0007](0007-mod-state.md). Do not silently downgrade an
installed mod.

Download and validate files before replacing existing ones. Stage changes so that a failed download or installation
does not destroy existing mods, and do not overwrite unrelated files. Validate archive entries and destinations,
including traversal and links, before extraction. Verify integrity when a trustworthy, understood checksum is available;
do not guess the meaning or format of catalogue hashes.

Require the game to be closed during file changes. Report progress and the outcome of each requested operation
accurately, including failures and any recovery needed; do not report the whole plan as successful if any operation
fails. Recheck the relevant installation state before applying changes.

## Alternatives considered

- Install immediately without a plan: fewer steps, but hides required mods and changes to MelonLoader.
- Install MelonLoader separately before any mod: simpler workflow boundaries, but adds an unnecessary separate step
  when the user approves both.
- Always use the newest loader without a choice: matches the original's default, but may not suit the game or mods.

## Consequences

- Test with local download and filesystem fixtures, including failed downloads, invalid archives, path traversal,
  conflicting files, missing dependencies, changed installation state and interrupted writes.
- Determine how catalogue requirements, version compatibility and checksums are represented before implementing
  dependency resolution or integrity verification.
- Backup, rollback, recovery and removal mechanisms require separate decisions. Installation must still preserve
  existing mods on failure and report any recovery problems.
- Proton launch configuration is governed separately by [ADR 0004](0004-proton-support.md).
