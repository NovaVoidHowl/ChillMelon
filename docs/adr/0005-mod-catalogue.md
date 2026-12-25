# 0005: Mod catalogue

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon aims for feature parity with CVRMelonAssistant, which retrieves the mod catalogue from
[`https://api.cvrmg.com/v1/mods`](https://api.cvrmg.com/v1/mods). The catalogue supplies mod IDs, aliases, categories
and version metadata, including download links and approval statuses. The original also retrieves a
[separate flag list](https://gist.github.com/Nirv-git/1963e20d855c401349820a93b4d2639b) for visual markers.

The catalogue is a remote service and may be unavailable, incomplete or change its response format. Cached information
can become outdated, including information about whether a mod is broken or retired.

## Decision

Use the CVR Modding Group API as the catalogue source, and retrieve the original assistant's separate flag list for
equivalent visual markers. Fetch and parse these as separate data sources and match flags to catalogue entries by mod ID.

Expose catalogue information needed for browsing, searching, mod details and subsequent management. Preserve relevant
identifiers, aliases, version information and statuses for the separate installed-mod identification and mod-state
decisions. Do not treat unknown or malformed data as a known valid status.

Keep the last successfully validated catalogue in a local cache. If refreshing fails, report the error and allow the
user to browse the cached catalogue, clearly marked as stale with its last successful refresh time. Cached catalogue data
is read-only: do not install or update mods, or automatically change installed mod states, based on it. If no valid cache
is available, show the error rather than displaying an empty catalogue as if loading succeeded.

The flag list is independent of the catalogue. If it cannot be loaded, report that markers are unavailable rather than
representing unknown flags as confirmed absent. The flag list's failure alone must not make a successfully refreshed
catalogue appear to have failed.

## Alternatives considered

- Require a live catalogue for all browsing: simpler, but prevents users from inspecting known catalogue information
  during an outage.
- Allow installation from stale catalogue data: more convenient offline, but may act on outdated versions or safety
  statuses.
- Maintain a separate ChillMelon catalogue: adds ongoing data maintenance and could diverge from the original source.

## Consequences

- Fetch data over HTTPS, check request and parsing failures, and replace the cache only after a successful validation.
  The cache must not be corrupted by an interrupted write.
- Test with local response fixtures rather than live network services, including unavailable services, malformed data,
  optional or unknown fields, failed cache writes and a missing cache.
- Verify assumptions about version ordering and API fields before relying on them; do not assume that the catalogue
  guarantees an ordering or hash format without evidence.
- The catalogue alone does not establish which mods are installed. Identification, state transitions and installation
  safety will be specified separately.

## Verified response fields

The maintained [CVRMelonAssistant `Mod` model](https://github.com/Nirv-git/CVRMelonAssistant/blob/997105eebc78b9059f7b607a3ec59f0482c88bcd/CVRMelonAssistant/Classes/Mod.cs)
contains the catalogue identifiers, aliases, versions and version metadata represented by the parser. Its
[API URL constant](https://github.com/Nirv-git/CVRMelonAssistant/blob/997105eebc78b9059f7b607a3ec59f0482c88bcd/CVRMelonAssistant/Classes/Utils.cs)
points to `/v1/mods`; its [catalogue loader](https://github.com/Nirv-git/CVRMelonAssistant/blob/997105eebc78b9059f7b607a3ec59f0482c88bcd/CVRMelonAssistant/Pages/Mods.xaml.cs)
deserialises that response. These client sources establish the fields consumed by the application, not an official API
specification. The model establishes the outer `_id`, `uploadDate`, `category`, `aliases` and `versions` fields.
Version entries include `_version`, `name`, `modVersion`, `modType`, `author`, `description`, `downloadLink`,
`sourceLink`, `hash`,
`updateDate`, `ChilloutVRVersion`, `loaderVersion` and `approvalStatus` fields. The
parser also accepts optional `fileName` and nullable `changelog` fields, and preserves `gameVersion` as raw JSON.

The core parser models these fields, keeps `fileName` and `changelog` optional, and preserves `gameVersion` as raw
JSON without assigning it semantics. For status interpretation, maintained-client code provides the evidence:
CVRMelonAssistant labels status `2` broken and `3` retired in its
[model](https://github.com/Nirv-git/CVRMelonAssistant/blob/997105eebc78b9059f7b607a3ec59f0482c88bcd/CVRMelonAssistant/Classes/Mod.cs#L37-L38).
CVRModUpdater counts status `1` as verified and permits update flows only when the status is `1`
([count](https://github.com/Nirv-git/CVRModUpdater/blob/776a59c4d3536515c080e60b19f4982091c8cee5/Core/CVRModUpdaterCore.cs#L169-L175),
[update checks](https://github.com/Nirv-git/CVRModUpdater/blob/776a59c4d3536515c080e60b19f4982091c8cee5/Core/CVRModUpdaterCore.cs#L374-L381),
[installed-mod checks](https://github.com/Nirv-git/CVRModUpdater/blob/776a59c4d3536515c080e60b19f4982091c8cee5/Core/CVRModUpdaterCore.cs#L397-L409)).
Accordingly, the parser interprets `1`, `2` and `3` as Good, Broken and Retired. These are maintained-client
interpretations, not an official API specification or proof of a mod's authenticity or safety. Other integers remain
unknown, while absent or null status remains missing. Additional properties are ignored for forward compatibility.
The parser does not infer version ordering or hash semantics, and parsing does not fetch or persist catalogue data.
