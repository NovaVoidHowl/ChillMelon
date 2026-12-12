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

The original [CVRMelonAssistant `Mod` model](https://github.com/knah/CVRMelonAssistant/blob/8acb06b03cdf342e29c3d42b538affe4a2bf385e/CVRMelonAssistant/Classes/Mod.cs)
is used with the endpoint declared in its
[API URL constant](https://github.com/knah/CVRMelonAssistant/blob/8acb06b03cdf342e29c3d42b538affe4a2bf385e/CVRMelonAssistant/Classes/Utils.cs)
and its [catalogue deserialisation](https://github.com/knah/CVRMelonAssistant/blob/8acb06b03cdf342e29c3d42b538affe4a2bf385e/CVRMelonAssistant/Pages/Mods.xaml.cs).
That model establishes the outer `_id`, `uploadDate`, `category`, `aliases` and `versions` fields, and the version
`_version`, `name`, `modVersion`, `modType`, `author`, `description`, `downloadLink`, `sourceLink`, `hash`,
`updateDate`, `ChilloutVRVersion`, `loaderVersion` and `approvalStatus` fields. The
[public API implementation's response types](https://github.com/UnusualNorm/CVRMelonModAPI/blob/main/src/types.ts)
also document `fileName` and `changelog` for versions, and define the numeric statuses as Good = 1, Broken = 2 and
Retired = 3. Its [response handler](https://github.com/UnusualNorm/CVRMelonModAPI/blob/main/src/index.ts) returns
the mod list at `/v1/mods`; its sample response also includes a top-level `name`. Live-response validation has since
confirmed that version entries may omit `fileName`, contain a null `changelog`, and include `gameVersion`.

The core parser models these fields, keeps `fileName` and `changelog` optional, and preserves `gameVersion` as raw
JSON without assigning it semantics. An absent or null approval status is represented as missing/unknown; supplied
unrecognised integer values remain distinct unknown statuses. Additional properties are ignored for forward
compatibility. These historical public sources do not guarantee that the live service has not changed. The parser
does not infer version ordering or hash semantics, and parsing does not fetch or persist catalogue data.
