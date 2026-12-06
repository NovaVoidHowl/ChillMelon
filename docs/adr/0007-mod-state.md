# 0007: Mod state and transitions

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon needs to show both what is present on disk and what the catalogue says about a mod. These are separate facts:
an installed mod may be outdated, broken or retired, while an unknown mod may be present without a catalogue match.

CVRMelonAssistant lists broken and retired mods separately and uses `Broken` and `Retired` subdirectories to move them
aside. Its Install or Update action can also return selected mods to active directories when their catalogue status
changes. ChillMelon must avoid changing files based on stale or ambiguous information.

## Decision

Represent and display the following as separate aspects of mod state:

- **Installation:** not installed, installed in an active location, or present in a `Broken` or `Retired` directory.
- **Identification:** uniquely matched to a catalogue entry, unknown, ambiguous or unreadable.
- **Catalogue status:** the recognised status supplied by the catalogue, including broken and retired; retain an
  unknown status when the value is missing or unrecognised.
- **Version relationship:** up to date, update available, installed version newer than the catalogue, or unknown when
  the versions cannot be compared reliably.

Do not treat a file in a `Broken` or `Retired` directory as active merely because it exists. Preserve its location and
reported version, and show both local location and catalogue status when they disagree.

When a fresh catalogue indicates that a uniquely identified active mod is broken or retired, show the proposed move
aside and perform it only after the user approves. When a previously moved-aside mod becomes available again, offer
restoration and wait for approval. Explain what will change before applying either transition.

Do not perform catalogue-based transitions for ambiguous or unknown matches, unknown catalogue statuses, or a stale
catalogue. Follow the read-only cache restrictions in [ADR 0005](0005-mod-catalogue.md) and the identification rules in
[ADR 0006](0006-installed-mod-identification.md).

Keep the original version strings visible. Compare versions only when their ordering is reliable; an unparseable or
unsupported version must not be assumed older or newer. Do not silently downgrade an installed newer version.

## Alternatives considered

- Move and restore mods automatically on catalogue refresh: convenient, but changes the user's installation without
  review.
- Only warn and leave all transitions entirely manual: gives control but does not provide the original's move-aside
  and restoration workflow.
- Collapse installation, catalogue status and version into one state: simpler to display, but hides important
  combinations such as an installed mod newly marked broken.

## Consequences

- Test status and location combinations, version comparison failures, ambiguous matches, stale catalogues, declined
  approvals and status changes in both directions.
- Report transition failures and show the actual state on disk; do not claim a move or restoration succeeded when it
  failed.
- The mechanics of safe moves, updates, backups and recovery are separate decisions. Approval does not permit
  overwriting unrelated files or bypassing the project's filesystem safety rules.
