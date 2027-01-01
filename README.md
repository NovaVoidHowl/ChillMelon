# ChillMelon

> [!WARNING]
> **Early development — ChillMelon is not ready to use.**\
> The project is in its initial implementation stage.\
> The CLI runs from source and can save settings. There are no releases yet.

ChillMelon is a planned native, cross-platform Rust application for managing ChilloutVR mods and MelonLoader. It aims
to provide an alternative to CVRMelonAssistant on Linux and Windows, including Linux users who run ChilloutVR through
Proton.

[![Project status: early development](https://img.shields.io/badge/status-early%20development-orange)](https://github.com/NovaVoidHowl/ChillMelon)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Issues](https://img.shields.io/github/issues/NovaVoidHowl/ChillMelon)](https://github.com/NovaVoidHowl/ChillMelon/issues)

## Table of Contents

- [About the Project](#about-the-project)
- [Planned Features](#planned-features)
- [Project Status](#project-status)
- [Desktop GUI](#desktop-gui)
- [Command line](#command-line)
- [Architecture and Distribution](#architecture-and-distribution)
- [Contributing](#contributing)
- [License](#license)
- [Contact and Links](#contact-and-links)
- [Acknowledgements](#acknowledgements)

## About the Project

CVRMelonAssistant provides ChilloutVR mod-management features through a Windows desktop application. ChillMelon aims
to bring those user outcomes to a native Rust application for Linux and Windows. The goal is feature parity, not a
line-for-line port or identical interface.

The project is intended to manage game files carefully. Planned file-changing operations use reviewable plans, explicit
approval, backups and recovery rather than silently changing a user's installation.

> [!NOTE]
> ChillMelon is an independent community project.\
> This application is not created by or affiliated with ChilloutVR or the ChilloutVR team in any way

## Planned Features

The current plan includes:

- Discovering and selecting ChilloutVR installations in Steam libraries.
- Browsing and searching the mod catalogue.
- Identifying installed mods, including unknown or ambiguous files, without executing mod DLLs.
- Planning and reviewing mod and MelonLoader installation, update and removal.
- Backing up changed files and recovering from failed or interrupted operations.
- Supporting Proton setup on Linux while keeping the game and its mods' platform requirements clear.
- Providing a desktop GUI, a CLI for automation and a separately started local service API, all using shared core
  behaviour and safety rules.

These are goals, not released features. The current core foundation discovers and validates installations, refreshes
the catalogue and reports installed-mod state. There is not yet a user interface for managing installations.

## Project Status

**Early development.**\
The repository contains a Rust core library, a small CLI, an Iced GUI shell and architecture decisions.
There are no builds, packages or releases to download.

The foundation inspects game files without modifying them. It can write its own configuration, catalogue cache,
lock files and empty SQLite database. Installation planning, mod and MelonLoader changes, backups and recovery are
not implemented.

Planning decisions are recorded in [the architecture decision records](docs/adr/README.md). These documents describe
the current direction and remaining open questions; they are not user or installation instructions.

## Desktop GUI

The **Theme** picker appears on every screen. **System** follows the desktop at startup and as it changes.
An unknown desktop theme uses **Dark**. On Linux, Iced uses the desktop settings portal.
Choose **Light** or **Dark** to override the desktop. Choose **System** to follow its latest setting again.

After setup, ChillMelon saves your choice in the YAML `theme` field (`system`, `light` or `dark`).
Older files without this field use **System**. If saving fails, the choice still applies for this session.

### Catalogue

Choose **Read local cache** to browse offline. Cached data is stale and flags are unknown.
Choose **Refresh** to fetch the catalogue and flags in the background. Only refresh writes to the shared cache.
On first refresh, browse the local cache while both requests run. If the disk cache becomes unavailable,
a failed catalogue request keeps the displayed catalogue and marks it stale. Fresh flags still replace
old markers. If flags fail to load or cannot be requested, the GUI clears old markers.
Use a dedicated cache folder outside game folders. If refresh fails, browse the last valid cache or see why
the catalogue is unavailable. The screen shows the last successful refresh in Unix seconds.
Flag errors appear separately. Search by name, alias or ID and select a mod for versions and approval statuses.
No game selection is needed. This screen never installs or updates mods or writes to game folders.

Build with `cargo build -p chillmelon-gui --locked`. Run from a desktop with `cargo run -p chillmelon-gui --locked`.

### Installations

Scan saved folders and Steam, then choose **Use**. To switch, choose another folder or enter a path and
choose **Check and use**. Each choice is checked before use. Unsaved folders work without registration.
Manual and Steam choices last for this session only. They leave any saved choice in place.

If settings are missing, choose **Set up settings**. Setup never replaces an existing file.
To save a checked folder, enter a unique name and choose **Register folder**.
Choose **Use** beside a saved name to remember it across restarts. ChillMelon checks the folder again
at startup. **Clear selection** forgets a saved choice or drops the current session-only choice.
If settings cannot be read or saved, check the error and scan again after fixing the problem.
These actions leave game files unchanged.

Run `cargo test -p chillmelon-gui --locked` without a desktop.

### Installed Mods

Select an installation, open **Installed Mods** and choose **Scan**. The scan reads active, Broken and Retired
folders under Mods and Plugins. It lists each DLL, its reported details, conflicts and scan issues.
Catalogue matches use the shared offline cache. Cached data is stale. If unavailable, identification is limited
to local metadata. Scans never modify game files or check for updates.

## Command line

Build with `cargo build --locked -p chillmelon-cli`. Run the resulting binary as
`chillmelon installation validate <path>`, or run directly from the workspace:

```sh
cargo run --locked -p chillmelon-cli -- installation validate "/path/to/ChilloutVR" --json
```

Use `--help` or `--version` for details. The CLI calls the core directly without a service or prompts.
Validation requires a path. Use `--` before a path starting with a dash, placing any options first.
It follows symbolic links and checks only for a `ChilloutVR.exe` file and a `ChilloutVR_Data` directory.
It cannot verify authenticity or completeness.

Run `chillmelon installation list` to print each saved ID, name and path in configuration order.
With `--json`, `data.installations` holds objects with string fields `id`, `name` and `path`.
An empty list succeeds with “No saved installations.” or an empty array.
Listing reads `.chillmelon/config.yaml` under your home directory. Loading an existing file may create
`config.lock` beside it. A saved GUI selection must name a listed installation.
Otherwise, listing fails with `invalid_configuration` (exit 2). Listing shows all entries
without marking the selection or checking whether saved paths still work.

Run `chillmelon config setup [--json]` once to create an empty configuration.
Setup never replaces an existing file. JSON returns `data.created` set to `true`.
Run `chillmelon installation add <name> <game-path> [--json]` to register a directory, for example:

```sh
chillmelon installation add "Main game" "/games/ChilloutVR"
```

Place `--` before the name if either value starts with a dash. Put options before `--`.
Registration requires existing configuration. It validates the game, saves its resolved path and trimmed name,
and prints the stable UUID (`data.id` as a JSON string). Duplicate names or paths fail.
Neither command selects a game or edits game files. Both write under `~/.chillmelon`.
The lock coordinates ChillMelon processes. Separate ownership and access checks protect configuration
against changes by other unprivileged local users.

Run `chillmelon installation discover [--json]` to scan Steam libraries without a target.
Human output lists each installation and scan issue, or says no installations were found.
JSON returns two arrays of strings in `data`, for example:

```json
{"schema_version": 1, "ok": true, "data": {"installations": ["/games/CVR"], "issues": ["Steam library path is not absolute: games"]}}
```

A completed scan exits with 0 even with no matches or with issues. Check `issues` before assuming the list is complete.
On Linux the locator may silently skip inaccessible Steam roots. An empty list does not prove Steam is absent.
Paths use replacement characters for invalid Unicode. Issue text is for display and may change.

By default, success goes to stdout and errors to stderr. With `--json`, the CLI writes one object for success or failure:

```json
{"schema_version": 1, "ok": true, "data": {"valid": true}}
```

```json
{"schema_version": 1, "ok": false, "error": {"code": "invalid_arguments", "message": "Invalid arguments. See --help."}}
```

For `config setup`, `installation add` and `catalogue refresh`, a successful operation exits with 1 if writing or
flushing its result fails, including a broken pipe. Saved changes remain in place. Read-only commands still exit
quietly on a broken pipe. A successful flush cannot prove the reader received the result. Check the exit status
and parse the entire output as one JSON object. Check `schema_version`, `ok` and the expected fields before use.

If the result is missing or incomplete, inspect saved state before retrying:

- After setup, run `chillmelon installation list --json` to check the configuration loads.
- After registration, match both the name and canonical path in `data.installations` from that command.
  Recover the UUID from the matching entry’s `id`. Do not guess if the match is unclear.
- After refresh, run `chillmelon catalogue list --json` offline with the same cache choice. Check the entries and
  `last_successful_refresh_unix_seconds`. Cached results are always marked stale.

Help and version use a string in `data.help` or `data.version`. Success exits with 0.

| Stable error code | Exit | Meaning |
| --- | --- | --- |
| `invalid_arguments` | 2 | Missing, extra or unknown arguments |
| `invalid_directory` | 2 | Missing path or wrong file type |
| `installation_not_found` | 2 | No saved installation matches the supplied name |
| `configuration_missing` | 2 | No saved configuration. Explicit setup is needed |
| `invalid_configuration` | 2 | Malformed or unsupported configuration |
| `configuration_read_failed` | 1 | Home directory, lock or file access failed |
| `configuration_conflict` | 3 | Setup target exists, duplicate name or path, or other store conflict |
| `configuration_write_failed` | 1 | Setup or registration could not safely save settings |
| `steam_discovery_failed` | 1 | Could not locate Steam due to an error |
| `inspection_failed` | 1 | Other file system error |
| `catalogue_unavailable` | 1 | No usable catalogue snapshot |
| `catalogue_not_found` | 2 | No entry matches the details selector |
| `catalogue_ambiguous` | 2 | Several entries match the details selector |

In schema 1, ignore extra fields. Treat unknown versions, states or error codes as failures.
Use codes for automation. Messages can change. Breaking changes require a new schema version.

### List installed mods

Use `chillmelon mod list --installation <name> [--json]` to look up a saved installation. For example:

```sh
cargo run -p chillmelon-cli -- mod list --installation Main --json
```

Names ignore surrounding whitespace and use full Unicode case folding. Quote names with spaces.
For a leading dash, use `chillmelon mod list --json --installation -- -Main`. Put options before `--`.
The CLI revalidates the saved path. It never uses the saved selection or guesses a path from a name.
Missing or invalid settings use the same errors as `installation list`. Both forms return the same scan output.

Run `chillmelon mod list <game-path> [--json]` with an explicit ChilloutVR directory. The CLI validates it first,
using the same errors and exit statuses as above. It scans DLLs in `Mods`, `Plugins` and their `Broken` and `Retired`
folders without executing them. Catalogue identification is unavailable. No catalogue is fetched or checked.
Recognised metadata describes the DLL and does not establish its catalogue identity or authenticity.

Human output shows files, metadata, inspection failures, scan issues and possible duplicates. In schema 1, `data` has:

- `identification` set to `unavailable`.
- `files` sorted by path, each with `path` and `inspection`. A `recognised` file has a `metadata` array of
  `name`, `version` and `author` strings. A `malformed`, `unsupported` or `unreadable` file has an `error` string.
- `issues` with `path` and `kind` (`missing`, `not_directory` or `unreadable`).
- `conflicts` with a shared `name` and an array of `paths`. All copies remain listed.

Paths are display strings and may replace invalid Unicode. A completed scan exits 0 even with issues or failed
inspections. Check both before treating an empty list as proof that no mods exist.

### Inspect installed mod state

Run `chillmelon mod state <game-path> [<cache-directory>] [--json]` or `chillmelon mod state --installation Main`.
The latter uses the same saved name rules as `mod list`. Both accept `--cache-directory <path>` and `--json`.
Use `--` before dash-prefixed values. This runs the same validated scan as
`mod list` and reads the shared or explicit cache. It never uses a saved selection, contacts a service,
or writes game or cache files. A completed scan exits 0 even if the catalogue is unavailable.

Schema 1 keeps the files, issues and conflicts above. Instead of a single identification field:

- `catalogue` reports `state` as `stale` with `last_successful_refresh_unix_seconds`, or `unavailable`
  with an `error` for a missing or invalid cache.
- Each file has a local `location`, an `identification` of `unique`, `unknown`, `ambiguous` or `unavailable`,
  a nullable `catalogue_id` and an array of `candidate_ids`. Offline `relationship` is always `unknown`.
  Cached versions never establish that an update is available.
- `catalogue_only` lists entries without a unique match. An `ambiguous_candidate` may still be installed.
  Files and entries have a separate catalogue `status` (good, broken, retired, missing or unknown).
  Unrecognised codes are retained in `status_code`. A null status means no single status was established.

### Catalogue browsing

```sh
chillmelon catalogue refresh
chillmelon catalogue list --json
chillmelon catalogue search "Example Mod"
chillmelon catalogue details 42
chillmelon catalogue list --cache-directory /data/chillmelon-cache
```

All four accept `--json`. Catalogue commands and mod state share one cache across games and frontends.
On Linux and Windows the default is `.chillmelon/cache/catalogue` under your home directory.
Missing settings use this default without setup. To change it, close ChillMelon and add a top-level key
to `.chillmelon/config.yaml` after explicit setup, for example:

```yaml
catalogue_cache_directory: '/data/chillmelon-cache'
```

Use an absolute path such as `'D:\ChillMelonCache'` on Windows. Remove the key to reset or use older versions.
No cache moves automatically. For one command, use `--cache-directory <path>` or keep the old positional
directory before the query or selector, after list or refresh, or after the game path. Combining both is an error.
Explicit paths bypass malformed settings only for offline commands without a saved name.
CLI and GUI refresh must read any existing settings, even with an explicit cache path.
Only refresh writes cache files. Refresh rejects recognised game directories and their subdirectories.
Both reject saved installation folders and their subdirectories even if game files are missing.
They resolve aliases and reject broken links or unresolved parent traversal.
On Unix, new cache directories and their missing parents
are private (0700 before umask). Existing permissions stay unchanged. Refresh does not create configuration.
On Windows, first refresh of the default cache uses the same protected application directory as setup.
It refuses unsafe existing application directories. Custom cache locations keep their own permissions.
This check cannot guard against path replacement, unregistered incomplete games or hostile links.
Use a dedicated, trusted cache directory outside the game. Refresh creates it if needed, reserves
`catalogue.json.sequence` under `catalogue.json.lock` and requests the CVR Modding Group catalogue and separate
GitHub flag list over HTTPS. These side files can change even on failure. A validated response atomically replaces
`catalogue.json` via a temporary file. Use an empty directory initially to avoid replacing unrelated files.
Refresh displays the result. List, search and details only read the named cache, without network access or writes.
No catalogue command checks installed mods, creates plans or installs anything.

Search matches a substring of the entry name, any alias or any version name, or an exact decimal mod ID.
It returns each matching entry once in cache order. No matches means success with an empty `mods` array.
Details selects by exact decimal ID or exact name, alias or version name. A numeric selector checks IDs only.
Exactly one entry must match, even when IDs repeat. Use the ID from search to resolve shared names.
Both commands trim the input and reject blank text. Text comparisons use Unicode lowercase.
Quote text containing spaces. Put `--` before dash-prefixed values and `--json` before `--`.

Details returns one entry in `mods`. Each version also has `description` and `approval_status`
(`good`, `broken`, `retired`, `missing` or `unknown`). No version is assumed to be the latest.

All return schema 1 `data` with `state` (`fresh` after successful refresh, `stale` for any cached result),
`last_successful_refresh_unix_seconds`, nullable `refresh_error` and `flag_error` messages, `flags` and `mods`.
Each mod has `id`, nullable `name`, `category`, `aliases`, `flag` and `versions` in source order. Versions give
`id`, `name`, `version` and `author`. When `flags` is `fresh`, a null flag means absent and zero is a raw marker.
Flags are never cached. Offline or failed flags mean `unknown` and null markers, independent of catalogue state.
A usable result exits 0 even on fallback. Check `state` before relying on freshness. Missing or invalid data
without a usable fallback gives `catalogue_unavailable` (exit 1). Invalid arguments exit 2.

## Architecture and Distribution

The planned application uses Rust and [Iced](https://iced.rs/) for its desktop interface. A shared core is intended to
serve separate GUI and CLI executables and a headless local service. The initial core provides read-only Steam
discovery and checks for the expected game executable and data directory; it does not verify game file authenticity
or completeness. Discovery reports individual scan errors alongside valid results. Discovery has been checked against
one real Linux Steam installation; other layouts and Windows still need real-installation validation. On Linux, the
Steam locator may omit inaccessible candidate Steam roots.

The core can explicitly initialise `~/.chillmelon/config.yaml`, add validated installations, rename them and save a GUI
selection. On Windows the directory is under the user's home directory and is marked hidden. Configuration access
uses a separate operating-system lock; saves use a temporary file and atomic replacement. Names are trimmed and
compared using full Unicode case folding, and saved paths are revalidated when selected. Existing invalid, unsupported
or unrecognised configuration is reported rather than overwritten. Saved installation paths must be absolute.
An absent saved path does not prevent adding another installation, while other path-resolution errors are
reported.

Configuration access rejects linked paths, extra file links and unsafe permissions. Checks cover the application
directory, its ancestors, the YAML, the lock and staged files before writing. Setup and saves create new files in
the checked directory. No automatic permission repair is attempted. Review any reported path and its contents
before explicitly changing permissions. Never trust previously exposed settings solely because access now passes.

- Linux checks each component without following links. Ancestors must belong to root or the effective user.
  Writable shared ancestors require sticky protection and trusted children. The configuration directory and files
  must belong to the effective user and deny group and other writes. Existing read access is allowed. New directories
  and files use 0700 and 0600 respectively, subject to umask. Atomic saves install a new private file.
- Windows holds directory handles without delete sharing through access and replacement, rejects reparse points
  and checks each ancestor for trusted ownership and rights to delete children or change permissions.
  Ancestors may allow shared reads or creation of siblings. TrustedInstaller is trusted on ancestors only.
  The application directory requires a protected access list. Only the effective user, SYSTEM and Administrators
  may have access there and on configuration files. The user needs full control, inheritable on the directory.

Relative configuration paths resolve once without following links. Parent traversal (`..`) is refused.

These are integrity checks for local filesystems that enforce these rules. They do not cover administrators,
same-account processes, previously granted open handles, or permission changes during use. They do not establish
the safety of saved game paths or enable game changes.

The lossless YAML editor preserves existing comments and formatting where possible; an unsafe edit is refused.
Close all ChillMelon processes before editing the configuration by hand: external editors may not honour its lock, and
the change check cannot eliminate every race. The core provides a parser and refresh path for the CVR Modding Group
catalogue response. Refresh fetches over HTTPS, validates with the parser, and replaces the local cache only after
successful validation by writing a temporary file and atomically replacing the cache file. If refresh fails, it
reports the error and falls back to any valid cached catalogue as stale with its last successful refresh time; stale
catalogue data is read-only and does not authorise mod installation or updates. If there is no valid cache, refresh
reports the failure.

Refresh reads at most 16 MiB of catalogue data and 1 MiB of flag data, plus one byte to detect overflow even
without a Content-Length header. An oversized catalogue triggers the usual stale-cache fallback. An oversized
flag list makes markers unavailable without affecting the catalogue.

Requests can overlap. Before fetching, cooperating processes reserve a sequence number in a `.sequence` file
beside the cache. A persistent `.lock` file protects both reservation and cache replacement. The lock is released
during network requests. If a later request has already saved a valid catalogue, the earlier caller receives that
snapshot as stale with a `Superseded` refresh error. Failed requests do not prevent earlier successes from being
saved. Refresh timestamps are for display only, so clock changes and equal timestamps cannot affect ordering.
Older caches without sequence numbers remain readable.

The independent flag list follows CVRMelonAssistant's
[FlagEntry model](https://github.com/Nirv-git/CVRMelonAssistant/blob/f063b183fba80dab3ba2743e22d3d059e72452f6/CVRMelonAssistant/Classes/Mod.cs#L42-L46)
and [ID matching](https://github.com/Nirv-git/CVRMelonAssistant/blob/f063b183fba80dab3ba2743e22d3d059e72452f6/CVRMelonAssistant/Pages/Mods.xaml.cs#L177-L193).
Catalogue entries and their versions must be JSON objects. Each flag-list object requires signed 32-bit integers
`_id` and `flag`. The last flag entry for each ID wins.
With `FlagListRefreshState::Fresh(flags)`, use `flags.get(&catalogue_mod.id)` to retrieve the raw marker, including
unknown values. Only a missing key in a fresh list confirms absence. A failed request or any malformed entry makes
markers unavailable and leaves the catalogue result and cache independent. The offline fixture uses invented values
in the client format. Marker meanings remain unspecified.

A [guarded operation writer](docs/guarded-operation-writer.md) is restricted to synthetic Linux and Windows tests.
Reopening requires an exact match with an acknowledged witness. Uncertain history blocks further writes.
Restoring both files to the same older state can evade this check.
Windows reports file flushes only. Directory metadata persistence remains unverified.

The core can explicitly initialise and validate an empty SQLite
database, but does not yet store operations, manage recovery, or implement archives. Missing databases are not
recreated automatically. Before creating a replacement, callers must warn about possible lost history and obtain
confirmation; creating one does not resolve interrupted work.

Automated recovery of the original SQLite database and specialised copy-only diagnosis are deferred beyond the initial
release. Resolving SQLite recovery issues may require manual assistance. Unexpected sidecars are preserved rather than
silently removed. This does not relax the planned safeguards for game-file backups and recovery.

Power failure during a future file-changing operation remains an unresolved risk. Synthetic process-termination
tests do not establish power-loss durability. Before enabling game-file changes, the required backup, coordination
and recovery safeguards must be implemented and verified; uncertain operations must not be silently retried.

The core provides read-only installed-mod discovery and DLL metadata extraction. It scans only direct entries in
`Mods`, `Mods/Broken`, `Mods/Retired`, `Plugins`, `Plugins/Broken` and `Plugins/Retired` for `.dll` files, keeping
each file path and location. Discovery is read-only:
it does not download, move, install or remove files. It uses
the MIT-licensed [`cildec` 0.1.0](https://crates.io/crates/cildec) to inspect PE and CLI metadata without loading or
executing the DLL. It recognises assembly-level `MelonLoader.MelonInfoAttribute` and `MelonModInfoAttribute`
referenced from an assembly named `MelonLoader`, with the `(Type, string, string, string, string)` constructor.
The `System.Type` parameter must reference `mscorlib`, `System.Runtime`, `System.Private.CoreLib` or `netstandard`;
these are simple-name checks, not authentication.
The [upstream MelonInfo definition](https://github.com/LavaGang/MelonLoader/blob/5aff4d9d7c16ae153aad2f1035114dbc2713bf99/MelonLoader/Attributes/MelonInfoAttribute.cs)
and [legacy definition](https://github.com/LavaGang/MelonLoader/blob/5aff4d9d7c16ae153aad2f1035114dbc2713bf99/MelonLoader/BackwardsCompatibility/Melon/MelonModInfoAttribute.cs)
are the sources for these forms. The attribute blob layout and serialised strings follow
[ECMA-335 II.23.3](https://github.com/stakx/ecma-335/blob/master/docs/ii.23.3-custom-attributes.md);
compressed lengths follow [II.23.2](https://github.com/stakx/ecma-335/blob/master/docs/ii.23.2-blobs-and-signatures.md).
Numeric version overloads, local Melon attribute definitions, named arguments and null name, version or author are
reported as unsupported rather than guessed. Named arguments with primitive, string or `System.Type` values are
checked for truncation before being reported unsupported. Complex named argument types are not fully decoded, so
their later truncation may also be reported as unsupported. Invalid named argument types and short unterminated
metadata identifiers are reported as malformed. Unresolvable constructor parents can
also make an unrelated attribute unsupported. Attribute values, including non-semantic and empty versions, are returned
as encoded, without executing MelonLoader's constructor defaults. Multiple recognised attributes are returned
separately. A matching name and assembly reference is not proof of authenticity.

Discovered files are reported individually as recognised, unreadable, malformed or unsupported. Recognised names are
matched against catalogue version names and mod aliases; a catalogue ID is attached only when it identifies a unique
catalogue entry. Unmatched and ambiguous names are preserved and reported per file. Duplicate DLLs remain separate
records, with conflicts grouped by unique catalogue ID and by exact recognised name. Alias and name groups with the
same paths are reported once. Directory enumeration failures are reported as location issues.

Use `mod_state(&discovery, &refresh.catalogue)` to view each DLL alongside the supplied catalogue. The core checks
names again against that snapshot. Each file keeps its inspection details and exact active, broken or retired location
even when the catalogue disagrees. The report retains scan issues and recalculates conflicts using the same
snapshot as the displayed matches. Files with different aliases conflict when they uniquely match the same ID.
Entries without a unique installation
appear in `catalogue_only`. Check `ambiguous_candidate` and scan issues before interpreting a missing match as absence.

The report preserves original version strings and all per-version statuses. It reports a common status only when all
versions agree, including missing or unrecognised values. The API has no verified rule for selecting the current
release from multiple versions. Only a fresh, unique match with one metadata record and one catalogue version can
yield a comparison. Both strings must be plain `major.minor.patch` with unsigned 64-bit decimal components and no
leading zeroes. Other formats, including pre-releases, give an unknown relationship.

The report retains the refresh outcome, including stale timestamps and errors. Stale data supports browsing with an
unknown version relationship. An unavailable catalogue leaves local inspection results visible without a current
match. No result authorises or performs file changes.

Current unresolved questions are documented rather than guessed. Name matching currently uses exact string equality; any
future case-folding or normalisation policy requires an explicit decision. Nested paths such as `Mods/Desktop/*.dll`
are intentionally not treated as active mods. If symlink handling needs stricter or broader behaviour, that requires
an explicit decision.

Inspection limits input to 16 MiB, metadata streams to 32, the sum of declared table rows to 65,536, custom
attributes to 8,192, local types to 4,096, individual attribute strings to 16 KiB, and total returned text to 1 MiB.
Table row limits are checked before `cildec` verifies table sortedness. Strict metadata parsing and additional
limits, including a shared 65,536-step local-constructor lookup budget, can reject otherwise usable DLLs.
Only indices needed for extraction are checked; this is not a full assembly
validator. The file API accepts an already-open regular file and a path for I/O error context; the caller controls
opening and blocking. The reader API reads at most 16 MiB plus one byte, including from growing or non-regular
streams. Neither API guarantees that a concurrent writer provides a consistent snapshot.

Tests use generated metadata and a compiler-produced synthetic fixture, not real mods or a network service. The
fixture sources are in `crates/chillmelon-core/tests/fixtures/`; `compiler_fixture.hex` stores its bytes in sparse
32-byte chunks. To reproduce it offline from the repository root with .NET SDK 8.0.428 and reference pack 8.0.34
installed at `/usr/share/dotnet`:

```sh
mkdir -p target/fixture-build
CSC=/usr/share/dotnet/sdk/8.0.428/Roslyn/bincore/csc.dll
REF=/usr/share/dotnet/packs/Microsoft.NETCore.App.Ref/8.0.34/ref/net8.0/System.Runtime.dll
SRC=crates/chillmelon-core/tests/fixtures
dotnet "$CSC" -nologo -noconfig -nostdlib -target:library -deterministic+ \
  -reference:"$REF" -out:target/fixture-build/MelonLoader.dll "$SRC/melonloader.cs"
dotnet "$CSC" -nologo -noconfig -nostdlib -target:library -deterministic+ \
  -reference:"$REF" -reference:target/fixture-build/MelonLoader.dll \
  -out:target/fixture-build/compiler_fixture.dll "$SRC/compiler_fixture.cs"
python -c 'from pathlib import Path; b=Path("target/fixture-build/compiler_fixture.dll").read_bytes(); print(len(b)); print("\n".join(f"{i:x}:{b[i:i+32].hex()}" for i in range(0,len(b),32) if any(b[i:i+32])))'
```

The final command prints the fixture text for comparison; neither compilation nor tests execute the fixture DLL.

On Linux, database initialisation refuses an application directory that is a symbolic link, is not owned by the
effective user, or does not have `0700` permissions. Validation also checks ownership, permissions and links for the
database and existing SQLite sidecars. Initialisation on both platforms refuses to replace or discard existing
sidecars, which may contain recovery data. Linux checks each path component for trusted ownership and replacement
permissions, and rejects symlinked ancestors; Windows holds directory handles without delete sharing during database
setup and validation and rejects reparse-point ancestors. These guards target other unprivileged users, not malicious
processes running as the same user or administrators. Windows setup and validation also check restricted directory,
database and existing sidecar ACLs. Tightening an existing directory is a separate, explicitly confirmed action that
can affect permissions on existing children and can partially succeed on failure.

The empty-database bootstrap uses a guarded connection, restricts SQLite temporary storage to memory, and checks its
live sidecars before committing. Database initialisation, validation and the writable-open check use a persistent
operating-system lock file to coordinate ChillMelon processes. Stop external SQLite clients before accessing the
database, as they do not honour this lock.

Validation and the writable-open check refuse existing SQLite sidecars and WAL-mode databases, preserving possible
recovery data. The writable-open check verifies the database identity and integrity before opening it for writing,
then closes the connection and releases the lock. A successful check does not authorise a later write. This is not yet
a general write or recovery API: recovery handling, allowed SQL, durability and crash recovery need further work.
Sensitive operation and recovery records remain disabled until their protection is established and tested on both
platforms.

A separate Windows CI experiment creates a temporary standard user on a disposable GitHub-hosted runner and requests
access to the protected directory, database, lock file and live SQLite sidecars. It passed on a GitHub-hosted Windows
runner. Impersonation, junction and concurrent-replacement tests also passed in Windows CI, as did the
guarded-connection, writable-open and lock tests. These results do not qualify other environments.

The YAML parser and lossless editor handle configuration, UUID and OS randomness libraries provide stable identifiers,
ICU handles Unicode case folding, the home-directory and temporary-file libraries support cross-platform storage, and
bundled SQLite provides the database engine. Rustix supplies a safe Linux effective-user-ID query.

Planned distribution targets include AUR, DEB, RPM and AppImage packages on Linux, and standalone executables on
Windows. These formats and platforms are not available yet and will require validation before release.

## Contributing

Contributions and planning discussions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and
[PROJECTRULES.md](PROJECTRULES.md) before contributing. The Rust workspace can be checked with `cargo fmt --all --check`,
`cargo test --workspace --locked` and `cargo clippy --workspace --all-targets --locked -- -D warnings`.

To report a problem or suggest an idea, [open an issue](https://github.com/NovaVoidHowl/ChillMelon/issues). Please do
not use issues to request support for installing or running ChillMelon yet.

Pull requests are automatically labelled for changes to ADRs, the core crate, and other documentation. The label
workflow uses `pull_request_target` without checking out or running pull request code. GitHub's Actions event policy
must allow that event for the label workflow, and the workflow and its configuration must be on the default branch
before they can run. The configured labels are removed when they no longer match, even if they were added manually;
other labels are left unchanged.

## License

ChillMelon is licensed under the [MIT License](LICENSE).

## Contact and Links

- Repository: [NovaVoidHowl/ChillMelon](https://github.com/NovaVoidHowl/ChillMelon)
- Issues and feature requests: [GitHub Issues](https://github.com/NovaVoidHowl/ChillMelon/issues)
- Reference project: [CVRMelonAssistant by Nirv-git](https://github.com/Nirv-git/CVRMelonAssistant)

## Acknowledgements

ChillMelon takes CVRMelonAssistant's user-facing mod-management capabilities as its feature-parity reference. It is
an independent reimplementation; the original project and its contributors are not responsible for ChillMelon.
