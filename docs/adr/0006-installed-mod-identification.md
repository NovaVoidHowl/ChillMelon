# 0006: Installed mod identification

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon must recognise mods already installed by another tool as well as those it installs itself. The original
CVRMelonAssistant scans the `Mods` and `Plugins` directories, including their `Broken` and `Retired` subdirectories.
It reads assembly-level `MelonInfoAttribute` or `MelonModInfoAttribute` metadata to obtain a mod's name, version and
author, then matches the name against catalogue names and aliases.

The catalogue identifies entries by ID, but an installed DLL's name or filename does not necessarily identify a single
catalogue entry. DLLs are untrusted input and may be invalid, unreadable or lack recognised metadata.

## Decision

Discover installed DLLs in the original assistant's mod and plugin locations. Inspect .NET assembly metadata without
loading or executing the DLL. Extract the mod name, version and author from supported MelonLoader attributes, retaining
the file path and location for each discovered file.

Match the extracted name against catalogue version names and aliases. Associate a DLL with a catalogue ID only when that
produces a unique match. If it matches multiple entries, mark it as unresolved and do not allow catalogue-based actions
for it. Do not select the first match or use the filename alone as proof of identity.

Show recognised metadata for unmatched mods as unknown or unverified, retaining their individual file paths. Report
unreadable, malformed or unsupported DLLs distinctly instead of silently treating them as absent. Do not delete or
modify files during identification. Preserve separate records for multiple DLLs even if they appear to represent the
same mod; flag conflicts rather than silently replacing one record with another.

Store the version as reported by the DLL, including versions that do not follow semantic versioning. Version comparison
and decisions about broken or retired mods are separate from identification. When using a stale catalogue, follow the
read-only restrictions in [ADR 0005](0005-mod-catalogue.md).

Use [`cildec`](https://docs.rs/cildec/) to read .NET metadata. It is MIT-licensed and its default configuration has no
dependencies. It exposes custom-attribute blobs but does not decode them, so ChillMelon must decode the supported
MelonLoader attributes itself with bounds checking and explicit errors.

An evaluation using `cildec` 0.1.0 and a sample-specific decoder recovered the name, version and author from two mod
DLLs. Both samples used `MelonInfoAttribute`; this does not establish support for all attribute variants or malformed
inputs. The decoder must be implemented and tested before relying on it.

## Alternatives considered

- Match filenames only: easy to implement but unreliable for renamed files and unrelated DLLs.
- Use a ChillMelon-owned installation database alone: cannot identify mods installed by other tools or users.
- Load DLLs to inspect their attributes: would execute untrusted code or require a .NET runtime; static metadata
  inspection avoids that.
- [`dotnetdll`](https://crates.io/crates/dotnetdll): decoded both sample attributes directly, but is GPL-3.0-or-later
  and brought substantially more dependencies in the evaluation.

## Consequences

- Name-based matching is not a security or authenticity check. Download verification and file operations need their
  own decisions.
- Test using isolated fixtures for both attribute forms, names and aliases, unmatched and ambiguous mods, duplicate
  installations, missing metadata, invalid DLLs and non-standard version strings.
- Implementing attribute decoding adds maintenance and testing responsibilities; unsupported forms must be reported
  rather than guessed. Account for `cildec`'s licence when distributing ChillMelon.
- Mod state transitions, removal and recovery are separate decisions; identification itself remains read-only.
