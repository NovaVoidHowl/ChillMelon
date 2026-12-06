# 0004: Proton support

- Status: Accepted
- Date: 2026-11-29

## Context

On Linux, ChillMelon runs natively while the Windows version of ChilloutVR can run through Steam Proton. The
[MelonLoader Linux guide](https://melonwiki.xyz/#/gettingstarted?id=linux-launch-instructions) says Windows games running
under Wine or Proton need a DLL override to load MelonLoader. For an empty Steam launch-options field, it gives:

```text
WINEDLLOVERRIDES="version=n,b" %command%
```

Existing Steam launch options may contain other settings, and the correct configuration can depend on the installed
game and MelonLoader version. Locating the game directory does not by itself identify an active Proton prefix or prove
that the game will launch successfully.

## Decision

Support managing the Windows game and MelonLoader files in the selected game directory on Linux without running
ChillMelon under Wine or Proton.

Offer to configure the required Steam launch setting on the user's behalf, but only with their explicit approval. Also
provide manual setup instructions for users who prefer to make the change themselves or when automatic configuration
cannot be performed safely.

Before any automatic change:

- Identify the relevant Steam installation, account and game; do not guess when they are ambiguous.
- Show the existing and proposed launch options and obtain approval for that specific change.
- Preserve existing options and DLL overrides. If they cannot be combined safely, explain the problem and offer manual
  setup instead of replacing them.
- Ensure that Steam configuration changes are not silently lost or overwritten. If a safe update cannot be guaranteed
  while Steam is running or its configuration has changed, stop and explain the required next step.

Report whether the configuration was applied, and surface failures. A configured launch option or installed loader is
not proof that MelonLoader or mods have run successfully.

Do not delete, reset or modify a Proton prefix as part of automatic setup. Do not assume a default prefix is the active
one. If a game or loader version needs additional runtime components, identify and document those requirements separately
before offering any changes.

## Alternatives considered

- Manual setup only avoids modifying Steam configuration, but leaves more work to the user.
- Automatically changing launch options without approval would be simpler to use, but risks changing existing settings
  without the user's knowledge.

## Consequences

- Automatic setup needs careful handling of Steam's per-user configuration, concurrent changes and existing launch
  options. Its implementation and supported Steam layouts must be verified; unsafe or ambiguous cases fall back to
  manual instructions.
- Test configuration changes using isolated fixtures, including existing options and overrides, multiple accounts,
  configuration changes between approval and writing, and failed writes. Test the end-to-end experience with real Steam,
  Proton and ChilloutVR before claiming support.
- MelonLoader version selection, installation and recovery are separate decisions. The Proton requirements should be
  rechecked against the chosen versions and relevant upstream guidance.
