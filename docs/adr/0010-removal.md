# 0010: Mod and MelonLoader removal

- Status: Accepted
- Date: 2026-11-29

## Context

CVRMelonAssistant can remove an individual mod, remove all mods and plugins, or remove MelonLoader separately. Its
bulk action deletes the entire `Mods` and `Plugins` folders, which may contain files it does not recognise.
ChillMelon needs equivalent capabilities without silently removing unrelated files or losing recovery information.

## Decision

Provide removal of selected installed mod and plugin DLLs, including DLLs in `Broken` and `Retired` directories. Show
unknown, ambiguous and unreadable files distinctly; permit removal of an explicitly selected file without guessing its
catalogue identity. Catalogue-based actions remain subject to [ADR 0006](0006-installed-mod-identification.md).

Provide two separate bulk actions:

- Select detected mod and plugin DLLs for removal, preserving other files.
- Clean up the complete `Mods` and `Plugins` folders, including their contents. Clearly identify this broader scope and
  preview the affected paths, including files that are not recognised as mods.

Remove MelonLoader separately. Remove only files that can be identified as belonging to MelonLoader; preserve mods,
plugins and user data. If ownership of a loader file, proxy DLL or directory contents is uncertain, report the conflict
and leave the uncertain files untouched rather than assuming they belong to the loader. Do not silently change Steam
launch options or Proton settings.

For every removal, show the selected installation and affected paths and obtain explicit approval before applying
changes. Explain that removing MelonLoader leaves installed mods unable to load until a suitable loader is installed.
Warn about known dependent mods when their requirements can be identified; do not silently remove dependencies or
dependants.

Require the game to be closed and recheck the selected installation and affected files before making changes. Do not
follow unsafe links outside the intended directories. Apply the backup, whole-plan rollback and interrupted-operation
recovery rules in [ADR 0009](0009-backup-and-recovery.md), including for full folder cleanup. If the contents change
after approval or cannot be safely enumerated and backed up, stop and request a new review rather than deleting
unreviewed data.

Report the outcome accurately, including failed removals and recovery problems. Refresh the displayed state from the
filesystem rather than assuming every selected file was removed.

## Alternatives considered

- Remove only recognised catalogue mods: safer by default, but cannot clean up unknown mods or match the original's
  full folder removal capability.
- Delete the `Mods` and `Plugins` folders for every bulk removal: simple, but risks removing unrelated files.
- Remove all mods and user data with MelonLoader: convenient for a full uninstall, but would unexpectedly remove
  content the user may want to keep.

## Consequences

- Test individual and bulk removals using isolated fixtures, including unknown and unreadable DLLs, broken and retired
  directories, unrelated files, unsafe links, changed paths, failed backups and partial failures.
- Loader ownership detection needs version-aware investigation and tests; a familiar filename alone is not proof of
  ownership. Preserve uncertain files and explain any incomplete loader removal.
- Backup coverage for folder cleanup must include all affected contents before removal. Existing recovery data and
  retained backups must not be included in the cleanup.
