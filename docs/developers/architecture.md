# Architecture overview

Addonium is a [Tauri 2](https://tauri.app) desktop app. A Svelte UI runs in the system web view
(WKWebView on macOS) and talks to a Rust core through Tauri commands. All logic lives in a Cargo
workspace of small crates. The Tauri crate only wires commands to them.

## Repository layout

```
/src-tauri          Tauri app crate: thin command layer only
/crates/core        domain types, state DB, sync snapshots
/crates/toc         TOC parsing, addon folder grouping
/crates/sources     source clients: CurseForge, Wago, WoWInterface, GitHub, GitLab, Tukui
/crates/matching    fingerprinting + matching pipeline
/crates/install     download, verify, atomic install, rollback, WTF backup and restore
/crates/launcher    Battle.net --exec, Blizzard Agent client + watchdog
/crates/news        feed fetching and normalisation
/crates/svparse     SavedVariables Lua-table parser (data only)
/ui                 Svelte 5 + TypeScript app (npm workspace)
/docs               this documentation site (MkDocs)
/fixtures           real-world samples for parser tests
```

## Crate map

| Crate (package) | Responsibility | Milestone |
|---|---|---|
| `addonium-core` | Domain types, local SQLite state, sync snapshots | M0 (stub), M1–M3, Sync and importers |
| `addonium-toc` | TOC parsing (encodings, flavour-specific TOCs) and multi-folder grouping | M1 |
| `addonium-sources` | One client per source behind a common trait; rate limiting, redaction | M2 |
| `addonium-matching` | TOC IDs → fingerprints → name search, with confidence | M2 |
| `addonium-install` | Download, verify, atomic swap, rollback, WTF backup rotation and restore | M3 |
| `addonium-launcher` | Battle.net `--exec`, Agent client behind a trait, watchdog | Launcher |
| `addonium-news` | Feed fetching and normalisation (excerpts only) | News |
| `addonium-svparse` | SavedVariables parsing as data, never executed | post-v1 |
| `addonium` (`src-tauri`) | Tauri commands: validate input, call a crate, map errors | all |

Packages are prefixed `addonium-` because a crate named plain `core` would clash with Rust's
built-in `core` library. Folder names stay short.

## Dependency direction

- `src-tauri` depends on the crates. **Crates never depend on `src-tauri`**, Tauri, or the UI.
- `addonium-core` depends on **no other workspace crate**. It sits at the bottom of the graph.
- Feature crates may depend on `addonium-core` and, where the domain needs it, on each other
  (for example `matching` on `toc` and `sources`). Keep the graph acyclic and shallow.
- Platform-specific code (paths, keychain, process control, Battle.net invocation) lives behind
  traits in the crate that owns it, so Windows and Linux are new trait implementations rather than
  rewrites (ADR-0006).

## Frontend

- `ui/` is plain Svelte 5 with Vite and strict TypeScript. There's no SvelteKit: a desktop app has
  no server rendering or URL routing to benefit from.
- **Typed bindings:** data types that cross into the UI live in Rust (mostly `addonium-core`) and
  derive `ts_rs::TS` under `cfg(test)`. Running `cargo test` writes their TypeScript definitions to
  `ui/src/lib/bindings/` (committed, never edited by hand). CI fails if they're stale. The
  production build carries no ts-rs code.
- `ui/src/lib/api.ts` holds one hand-written wrapper per Tauri command, typed with those bindings.
  Command names and arguments aren't generated. `tauri-specta` would generate them too, but its
  Tauri 2 line is still a release candidate; revisit when it's stable (#51).
- The Addons pane is split up under `ui/src/lib/addons/`. `pane.svelte.ts` holds its state and
  actions in one class (`AddonsPaneState`), which `AddonsPane.svelte` creates and shares with its
  components through Svelte context (`providePane`, `usePane`), so they need no long prop lists.
  `review.ts` and `text.ts` are pure helpers: what a review means, and the pane's wording.
  The components are the toolbar, the confirm banner, a row, its details, and the details'
  sections (where it comes from, its update, updates, rollback, removal), with `ConfirmBox` for
  the question asked before an action changes files. Their styles are one stylesheet,
  `addons.css`, with every rule under the pane's `.addons-pane` wrapper.
- In production the UI loads from Tauri's custom protocol under a strict Content Security Policy:
  no remote scripts, styles or connections, only Tauri's IPC channel. The dev server gets a
  slightly looser policy for hot reload (`devCsp` in `tauri.conf.json`).
- **Visible activity:** anything that takes time shows it is running (a spinner, "Checking…", a
  progress ring) without blocking the rest of the app. Outcomes are toasts (`toast.svelte.ts`);
  errors the user must fix stay next to the control.
- **Status bar** (`StatusBar.svelte`): the version chip checks for app updates. When an update
  is found, the chip opens release notes with Install now / Later and then shows real download
  progress, which `install_update` streams over a Tauri `Channel`. The bar and Settings share one
  update state (`updates.svelte.ts`), so they always agree.

## State database

The local state lives in one SQLite file (ADR-0009):
`~/Library/Application Support/app.addonium.addonium/state.db` (`dev/state.db` in debug builds,
seeded from the release's on first run; see [Local development setup](setup.md#where-things-go)).

- If setup fails, for example on a database from a newer schema, `startup_failed` shows the error
  in a native dialog (`rfd`, on the main thread before the event loop) and exits. Otherwise Tauri
  would panic with the message on stderr only.
- `addonium-core::Store` opens it at startup, in WAL mode with foreign keys on. The app shares one
  `Store` behind a mutex, and commands use it off the async runtime threads
  (`spawn_blocking`).
- **Migrations** are the append-only `MIGRATIONS` list in `crates/core/src/store.rs`.
  `PRAGMA user_version` records how many have run, and each runs in its own transaction, so a
  failing step rolls back and leaves the previous schema intact. Never edit or reorder a shipped
  step; add a new one.
- A database written by a **newer** Addonium (higher `user_version`) is refused with an
  explanation rather than opened. Downgrades aren't supported.
- **Settings** are a key/value table with JSON values (`Store::setting` / `set_setting`). Keys are
  namespaced, for example `launcher.order`. Secrets never go here (hard rule 5): API keys live in
  the Keychain.
- **Sources:** `sources.order` (the user's order; defaults to Tukui, CurseForge, Wago,
  WoWInterface, GitHub, GitLab, with sources missing from a stored order appended, so an older order keeps
  its sequence) and `sources.enabled`. **No source is
  enabled until the user chooses in onboarding**, so nothing is contacted before they agree.
- **Mappings** (migration 2, table `mapping`) record which source project each installed addon
  comes from: one row per game version folder, addon (its group's root folder) and source, with
  the project ID, channel, how it was matched (`tocId`, `fingerprint`, `name`, `user`) and whether
  the user confirmed it. Enumerated columns have `CHECK` constraints, and a value the app doesn't
  know is reported as an error rather than guessed. Migration 6 rebuilt the table so `source`
  accepts `tukui` and `gitlab`; a source added later needs its own rebuild.
- **Installed releases** (migration 7, table `installed`, ADR-0013): per game version and addon,
  what Addonium last installed. That's the source, project, release ID, version, folders, the
  main TOC's version just after the install, when, and the release before it, which rollback
  re-downloads. `Store::record_install` fills in the previous release: a new release moves the
  old one there, while a reinstall or a change of project doesn't. Without a record, it keeps the
  previous release the caller gives: for an addon's first update, the release matching proved
  the files were (#248).
- **Addon groups** (migration 8, table `addon_group`, #159): per game version, which addon
  (`member`, a main folder the scan finds on its own) ships in one download with another
  (`root`). Learned from exact release matches; folder names only.
- **Update all game versions** (`update_all_game_versions`, #25) runs `check_addons` and then
  `update_addons` for each game version with a confirmed mapping, one after another, so each
  takes its own `WTF` backup. It picks addons with `AddonReview::updatable_in_bulk` (the rule the
  pane's Update all mirrors) and leaves out ignored and pinned ones. Progress
  (`AllVersionsProgress`) and one `GameVersionUpdates` per game version go back to the UI.
- **Addon choices** (migration 5, table `addon_setting`): per game version and addon, the
  user's ignore choice (`NULL` means the default) and, since migration 10, whether it's
  **pinned** (#25). `update_addons` refuses a pinned addon, and the UI leaves it out of Update
  all. The channel an addon follows lives on its mappings (`Store::set_addon_channel` changes
  them all). An update that renames the main folder carries the channel and pin over.
- **Folder hashes** (migration 9, table `folder_hash`, #166): per game version and addon folder,
  its CurseForge fingerprint and Wago hash, the `stat` signature the folder had when they were
  computed (file count, total size, newest modification and status-change times, inode) and the
  version of the hashing rules (`addonium_matching::HASH_RULES`). They're hashes of the user's
  own files, not source data. See [How a check decides what to hash and ask](#how-a-check-decides-what-to-hash-and-ask).
- **Mappings and installed releases are the only source-related data stored** (ADR-0010): IDs
  and versions, never API payloads or download URLs. Project details and releases are fetched
  when the user checks.
- Inspect a local database with `sqlite3 "$HOME/Library/Application Support/app.addonium.addonium/state.db"`.

## Source clients

`addonium-sources` has one client per source behind the `SourceClient` trait: `verify`, `project`,
`search` and `releases` (per client family, newest first, every channel). They share one HTTP layer
with rolling-window rate limits, retries and redaction (ADR-0010). What they return (`Project`, `Release`, `Module`)
lives in memory only; it's never stored.

A `Project` carries a `Listing` for search results (#253): downloads as that source counts them
(not comparable between sources), when it last changed, and an https logo URL. CurseForge gives
all three (`downloadCount`, `dateModified`, `logo.thumbnailUrl`). Wago gives downloads and
`thumbnail_image`, and its newest release's date. WoWInterface gives downloads and `lastUpdate`
but no logo (its images are screenshots). Tukui gives `last_update` and a logo, but no download
counts. GitHub has no search (ADR-0012), so it lists nothing.

`logo::fetch` downloads a logo for the UI, whose Content Security Policy loads no remote images.
It goes through the keyless `Downloader`: HTTPS only, at most 256 KiB, and only PNG, JPEG or WebP,
told by the first bytes rather than the server's content type, so an SVG (which can carry
scripts) or a mislabelled page is refused. It returns a `data:` URL, which the caller keeps in
memory for the session.

**CurseForge** (`curseforge::Curseforge`, key sent as `x-api-key`):

- **Client families → version types.** Each family maps to CurseForge's game version types. Wrath
  covers both Wrath Classic (73713) and Titan Reforged (81212), and their releases are merged.
- **Withheld distribution.** A project with `allowModDistribution: false` is
  `Distribution::Withheld`, and its files have no `downloadUrl`. Such releases have no download URL
  and Addonium never asks CurseForge for one another way (hard rule 6). Every recorded file of a
  withheld project had `downloadUrl: null`, and every file of an allowed one had a URL.
- **Fingerprints.** `match_fingerprints` looks folders up in batches of 200. A hit counts only when
  the returned file is a World of Warcraft file **and** has a module with the folder's name and
  fingerprint, from exact or partial matches. The lookup also returns other games' files whose
  whole-file fingerprint collides, and such a collision can hide the real file. Matching then falls
  back to the TOC's project ID (#19).
- **Channels.** `releaseType` 1/2/3 maps to stable/beta/alpha. Unavailable files are left out.

**Wago Addons** (`wago::Wago`, key sent as `Authorization: Bearer <key>`):

- **The client endpoints aren't in Wago's public docs**, which cover the author upload API and game
  data. Everything was verified live (#91):
    - `GET /api/external/addons/{id}?game_version=…` returns details and the newest release per
      channel for that game type.
    - `GET /api/external/addons/_search?query=…&game_version=…` searches.
    - `POST /api/external/addons/_match` matches installed folders.
  No key gives 401, and an unknown ID gives 404.
- **Game types:** `retail`, `mop`, `wotlk`, `bc`, `forever`, `classic` (documented in
  `GET /api/data/game_versions`). There's **no Cataclysm**, so Cata Classic gets no Wago results.
- **Matching:** `match_folders` sends folder names and `addonium_matching::wago_hash` values in
  batches. A hit counts only for a folder whose name and hash are a module of the matched release.
  Results also carry Wago's record of the addon's CurseForge and WoWInterface IDs.
- **Rate limit:** at most 50 requests in any 60 seconds (the documented limit is 60 per minute
  per account). Requests within that go out at once.
- **Keys:** the key is redacted on its own, so a server echoing the bare key can't leak it. The
  HTTP layer writes the `Bearer ` prefix itself.
- Wago's release labels can bundle addons. Questie's Wago package includes QuestieDB
  (`v12.20.0+v1.1.14`), so matching maps both folders to Questie on Wago.

**WoWInterface** (`wowinterface::Wowinterface`, public `api.mmoui.com/v4` API, no key):

- **One current file per project.** There's no release history or channels, so `releases` returns
  at most one stable release.
- **Compatibility comes from the file list** (`filelist.json`, about 4 MB for every addon). Nearly
  half the entries have no `gameVersions`, so the per-folder `apiVersion` interface numbers are
  used too, ignoring placeholders such as `#######`. Interfaces from 6.x to 9.x count as old
  Retail. An entry declaring nothing is offered rather than hidden.
- **The file list is fetched at most once per client** and kept in memory only. Create a new
  client per user action (matching, Check sources) so results are current.
- **Download links and checksums** come from `filedetails/{id}.json`. An unknown ID is a 404,
  which becomes not found. Release IDs are the archive checksum, since WoWInterface has no file
  IDs.
- The file list sends `null` for some lists and strings; those are read as empty.

**Tukui** (`tukui::Tukui`, `api.tukui.org/v1`, no key; ADR-0012, #143):

- **Permission:** Tukui staff allowed the use of their API on 2026-12-21, asking for a proper
  User-Agent. Requests send the shared `Addonium/<version> (+https://addonium.app)`.
- **One list** (`/v1/addons`, ElvUI and Tukui today) holds every addon's current version,
  folders (`directories`) and supported patches. It's fetched once per client, like WoWInterface's
  file list. Projects are found by ID (`-2`) or slug (`elvui`).
- **Matching:** the TOC's `X-Tukui-ProjectID` (High), and projects listing the main folder
  (High when unique with exactly the installed folders, else Medium). That's the same rule as
  WoWInterface (`decide_listed`).
- **One current stable release**, with the version as its ID. `patch` strings become interface
  numbers, then client families (`5.5.4` → Mists). `last_update` is a date, read as midnight UTC.
- **Download URLs carry a per-request token.** They're kept out of debug output and never
  stored. Tukui publishes no checksum.

**GitHub Releases** (`github::Github`, `api.github.com`, optional token sent as
`Authorization: Bearer <token>`):

- **A project is a repository**, `owner/repo`, lowercased (GitHub ignores case in repository
  paths). `github::repo_path` also reads github.com URLs, which is how WowUp records GitHub addons. There's no name search (ADR-0012): projects come from
  imported records, other sources' links and the user.
- **Files are chosen in `forge.rs`**, shared with GitLab. The BigWigs packager's
  `release.json` names the file per game version by interface number and wins when present.
  Otherwise file names decide (`-classic`, `-bcc`, `-wrath`, `-cata`, `-mists`, `-mainline`). An
  unmarked file suits every game version, unless another file is marked, which makes it the Retail
  build. `-nolib` files are skipped.
- **Only uploaded files count.** Drafts, uploads in progress and releases without a suitable file
  are left out, and the generated source archives are never used: they lack the packager's
  libraries and `@project-version@` replacement.
- **Channels:** `alpha` or `beta` (optionally with a number) in the tag or name, else beta for a
  GitHub prerelease, else stable. Release IDs are the asset ID.
- **Quota:** 60 API requests an hour without a token, 5,000 with one. A check costs one request
  per repository; `/rate_limit` (used by Verify) costs none. A 403 with
  `X-RateLimit-Remaining: 0` is reported as rate limiting, not as a bad token.
- **Downloads go without the token.** `release.json` is fetched from github.com by a second
  client with no key, and only when its URL is on github.com. Keyless clients follow HTTPS
  redirects to other hosts (GitHub's file CDN). Clients with a key still never do (ADR-0010).

**GitLab Releases** (`gitlab::Gitlab`, `gitlab.com/api/v4`, gitlab.com only, optional token
sent as `PRIVATE-TOKEN`, #142):

- **A project is its full path**, `group/project` or `group/subgroup/project`, lowercased (GitLab
  finds paths regardless of case), and URL-encoded for the API (`/projects/group%2Fproject`).
  `gitlab::project_path` reads bare paths and gitlab.com URLs, where the path ends at `/-/`. No
  name search (ADR-0012), as on GitHub. The author shown is the top-level group or user.
- **Releases** come from `/projects/:path/releases` (the 10 newest). Upcoming releases (dated in
  the future) are skipped. GitLab has no prerelease flag, so the channel comes from the tag or
  name. Release IDs are the link's ID. Links carry no size or checksum.
- **Files are links**, which may point at any host. The file is chosen in `forge.rs` among all
  of a release's links (screenshots and runbooks aside), and then refused unless it's on
  gitlab.com: a file for that game version elsewhere means the release offers nothing for it,
  rather than another file standing in. The generated source archives (`assets.sources`) are
  never read.
- **Quota:** gitlab.com allows 60 unauthenticated API requests an hour per IP. Verify lists one
  public project; a rejected token gives 401 there too.
- **Downloads go without the token**, by a second client, as on GitHub; `release.json` is
  fetched only from gitlab.com.

## Matching

`addonium-matching` matches each installed addon (a folder group) to source projects, per game
version, in two phases:

1. **`gather`** asks the enabled sources for evidence:
    - CurseForge: fingerprint hits, the projects behind TOC IDs and hits, and the recent releases of
      TOC-named projects whose main folder had no hit (the collision fallback, #89).
    - WoWInterface: projects by TOC ID, and projects containing an installed main folder, both from
      one in-memory file list.
    - Wago: hash matches for every folder, and the projects behind `X-Wago-ID`s no hit covers.
2. **`decide`** is a pure function that turns evidence into ranked candidates per addon. Each
   candidate has a `Confidence` (Low, Medium, High, Certain). Each addon also gets a `LocalState`:
   it matches a release, it's *modified locally*, or it's unknown. A release match from **any**
   source wins: a Wago build isn't modified just because CurseForge's build differs. The rules are on the
   [integrator page](../integrators/index.md#how-your-addon-gets-matched).

The sources are asked at the same time. Per-addon lookups (TOC-named projects, collision
fallbacks, name searches) run concurrently, up to 8 at once, within each source's rolling-window
rate limit (ADR-0010 amendment). Addons are hashed in parallel, and each folder's files are read
once for both the CurseForge fingerprint and the Wago hash. On a real install (release build) a
game version takes about 0.5–0.7 s to hash from scratch and 1–2 s to match. A check doesn't do
either for addons it already knows; see the next section.

### How a check decides what to hash and ask

Hashing reads every counted file (QuestieDB alone is 191 MB), and matching asks every enabled
source about every addon. A check (#166) skips both wherever stored facts already answer the
question. Whenever something is uncertain it hashes and matches, so it never reports "up to
date" from stale data.

**What to hash** (`addonium_matching::prepare_check`, before any request):

1. **Untouched installs aren't hashed.** A confirmed addon with an `installed` record qualifies
   (`unchanged_since_install`) when all of these hold:
    - its main TOC still shows the version recorded at install;
    - every folder of the addon came with that install;
    - every installed folder is there, and the newest status-change time (`ctime`) of anything
      inside is no later than `installed_ms`.

    The record then names the installed release. `ctime` is set by the kernel on every write,
    rename or replacement, and no program can set it back, unlike the modification time, which
    unzipping restores. Platforms without `ctime` never qualify. One assumption: an edit in the
    same second as an install, on a file system that keeps whole seconds only, would go unseen.
2. **Everything else goes through the hash cache** (`HashCache`). Each folder's `stat`
   signature is taken first (`folder_signature`): the same walk as hashing, without reading
   files. Kept hashes count only when the signature and `HASH_RULES` are unchanged. Any edit
   changes the file count, the total size or a time, and replacing the folder changes its
   inode, so local edits are hashed again and still show as *modified locally*. A folder
   changed within 3 s of hashing isn't kept: on file systems with coarse timestamps, another
   write in the same tick wouldn't change the signature. A folder that can't be hashed gets no
   hashes, and nothing is kept for it. `check_addons` saves the new hashes afterwards
   (`Store::save_folder_hashes`) and forgets those of folders no longer installed.

**What to ask** (`addonium_matching::check`):

- **Confirmed addons skip matching.** Their projects' releases are fetched directly, together
  with the projects for display: one request per source for CurseForge, WoWInterface and Tukui,
  and one per project for Wago (`Wago::project_and_releases`). GitHub's display name comes from
  the `owner/repo` ID. This runs at the same time as matching for unconfirmed addons. The
  review then shows only the confirmed project, so switching sources means forgetting the
  confirmation and checking again.
- **Their installed release is known without matching** (`confirmed::settle`) when:
    - the addon is an untouched install: the record names it; or
    - the source is CurseForge: its releases list each folder's fingerprint, and the newest
      release with the main folder's fingerprint is the installed one, as a fingerprint match
      would say.
- **Any other confirmed addon is matched afterwards**, as before, so its local state (a release
  from any source, or modified locally) comes out the same. That covers files no recent
  CurseForge release has (modified, or older than the list), Wago (its releases list no hashes),
  and WoWInterface, GitHub and Tukui addons Addonium didn't install.
- **A confirmed project that withholds its downloads is always matched**, so the sources its
  author also publishes to are found and offered (hard rule 6).
- **Unconfirmed addons are matched**, then their preselected sources' releases are fetched. A
  preselected project with no stable release for the game version hands over to the next source
  (`no_release`, below).
- **Release groups** compare files, so an untouched install that an exact match names is hashed
  then (`CheckScope::hash_addon`).

When every addon is confirmed and settled, a check makes no matching requests at all: only one
release lookup per project.

### Running a match

`match_addons` runs both. It then searches by title for addons that need it (nothing confident, or
only withheld projects), and decides again. A source that fails is reported in
`MatchReport::failures`, and the other sources still count. `AddonMatch::proposals` gives the best
candidate per source at Medium or above: what the UI offers for confirmation. Only confirmed
mappings are stored.

**Contested projects** (#218): when two or more projects on one source are High (two managers'
records naming different repositories, a TOC ID and a record that disagree) and no candidate on
that source is Certain, `decide` demotes them to Medium and lists them in
`AddonMatch::contested`. `proposals` then gives all of them for that source instead of one, so
the conflict reaches the user rather than being settled by name order.

**Confirmation** (`addonium_matching::review`, #20) turns a run into one `AddonReview` per addon
for the UI:

- The proposals, in the user's source order. Each says whether its source is usable now
  (`source_usable`): turned on with a client, so with a key where one is needed (#219).
- `contested`: the sources whose proposals conflict (see above).
- The source to **preselect**: availability before order (spec §4). Among sources that can
  deliver the addon (usable, not withholding it, not contested), the highest-ordered one with a
  High or Certain match wins. A Medium one is preselected only when no source is that sure.
  `withheld_above` lists the withholding sources passed over, so the UI can say why; the UI
  words unusable ones from the source settings.
- `no_release` (#229): sources whose proposed project has no release on the stable channel for
  this game version, which are passed over too. After a check fetches the preselected projects'
  releases, a preselected project whose stable check has no latest release is added there. The
  next deliverable source is then preselected and its releases fetched, round by round (at most
  one round per source). A source whose releases couldn't be fetched isn't ruled out. With no
  source left, nothing is preselected, so Confirm all leaves the addon out.
- Which sources are usable comes in as a `SourceChoice` (the user's order and the usable
  sources), so the rules stay pure. `check` derives it from its clients (`usable_sources`).
  `current_reviews`, which rebuilds reviews without checking, gets it from the settings
  (`addonium_sources::setup::usable_sources`, no Keychain access) and preselects again, so
  turning a source off after a check takes effect at once. Confirmed mappings are untouched.
- The local state: a known release, modified locally, or unknown.
- The confirmed mapping, if there is one.

The app's commands:

- `check_addons` prepares the game version's addons, skipping ignored ones (hashing only what
  needs it, see above), and runs `check` with the enabled sources' clients and, if the user
  chose them, imported records. It records the check time, keeps the new folder hashes, and
  keeps the reviews **in memory for the session** (ADR-0010).
  With the `check_addons_on_start` preference on, the Addons pane calls it once per app session
  for the game version it opens on (#235): only after that version's scan and reviews are read,
  only if an addon is confirmed and a source is usable, and without error toasts. The decision
  lives in a module-level flag of `ui/src/lib/addons/pane.svelte.ts`, so reopening the pane doesn't repeat it.
  `startup_check_game_versions` (#254) lists the game versions to check instead, by folder; empty
  means the one the pane opens on. `Preferences::validate` accepts at most 32 distinct names
  shaped like game version folders. Folders that no longer exist are skipped. The others are
  checked one after another after the shown one, each only if `addon_reviews` shows a confirmed
  addon. Their results stay in the backend's per-folder cache, and the pane shows each one's
  update count on its game-version button until it's opened.
- `confirm_addon_source` accepts only a project that session's check proposed for that addon.
  `Store::confirm_mapping` makes it the addon's **only** mapping, so the user's pick wins over
  the source order, and keeps the addon's channel.
- `confirm_all_addon_sources` confirms every unconfirmed, uncontested addon whose preselected
  match is High or Certain (`AddonReview::confirmable_in_bulk`). `forget_addon_source` removes an
  addon's mappings.
- `addon_reviews` returns the session's reviews merged with the stored confirmations. After a
  restart only the confirmed source is known, until the next check.
- `open_source_link` also opens a project page that session's check returned, such as a
  CurseForge page, whose address can't be built from an ID.

**Update availability** (`addonium_matching::updates`, #20 slice 2): `addonium_matching::check`
fetches recent releases (`SourceClient::releases`, up to 8 at once, each project once) for every
confirmed mapping among the checked addons and, for unconfirmed ones, for the preselected source
once matching found it. Confirming the preselected source (one by one or with Confirm all) then
shows its update check at once, without another round of requests.

`assess` picks the newest release on the addon's channel: stable takes only stable releases,
beta also betas, alpha everything. It compares that release with what's installed:

- **By release ID** when fingerprints identified the installed files as a release on the same
  source. Dates break ties: a newer beta installed on the stable channel counts as up to date.
  An installed release missing from the recent list counts as older.
- **By version number** otherwise. The installed TOC version's longest run of digits and dots
  must appear as a whole in the release's version, so `11.2.3` matches `DBM-Core-11.2.3`, but
  `1.2` doesn't match `1.2.3`.
- Files modified locally are `Unknown`.

The results are kept with the review (`prepared_updates`, backend only), **one per channel**
(`assess_channels`), so `set_addon_channel` shows the new channel's latest release without
another request. `update`, the one the UI sees, is the one for the confirmed source, project and
channel: confirming a source that wasn't prepared shows none until the next check. After an
update, `AddonReview::mark_updated` marks the followed channel up to date and compares the other
channels' latest releases with the installed one by version and release date. The Addons pane derives the row
icon and "updated at source" from it. Like everything else from sources, it's kept in memory
only (ADR-0010).

**Progress:** a check streams `CheckProgress` messages over a Tauri channel (`on_progress`):
each matched addon's review once matching settles it (right after gathering, or when its name
search returns), with `pending` set if a release lookup follows, then again when that lookup
returns. A confirmed addon that skips matching is reported once, when its project's releases
arrive.
The pane fills rows in from them; the final `AddonCheck` is authoritative and is what the
session cache and confirmation commands use, so confirming waits until the check is done.

The match runs on a blocking thread with `block_on`. rustc can't prove the pipeline's future is
`Send`, because its closures take borrowed IDs inside `buffer_unordered`
(rust-lang/rust#102211).

**Importing from other managers** (`addonium_matching::import`, #105, #145): users switching from
WowUp, WowUp-CF, instawow, the Wago App, the CurseForge app, CurseBreaker or LemonUp already have an exact record of where each addon came from. `detect(home, game_dirs)`
finds their data folders under the home folder, and CurseBreaker's file in the game version folders it's given (the setup summary passes every discovered game version; a check passes its own). `read` dispatches per manager:

- **WowUp / WowUp-CF** (`read_wowup`): `addons.json` plus **only** the `wow_installations`
  setting of `preferences.json`. No other setting is read, since some may hold keys. Each
  installation's app bundle path gives its game version folder.
- **instawow** (`read_instawow`, #148): one profile per game version under `profiles/<name>/`.
  The profile's `config.json` gives `addon_dir`, whose `…/<version>/Interface/AddOns` path gives
  the game version folder. The package database (`db.sqlite`, `PRAGMA user_version` 1) is
  **copied** with its write-ahead log to a temporary folder and read there, since instawow may be
  running. Another database version is refused with a clear error. `pkg.source` maps `curse`,
  `wowi`, `wago` and `github` to sources; `tukui` waits for #143. GitHub packages keep the numeric
  repository ID in `id`, so `slug` (`owner/repo`) is used. CurseForge versions are stored as
  `<display name>_<file ID>`, and the suffix is dropped. `pkg_options.any_release_type` (allows
  prereleases) maps to the beta channel. The top-level `config.json` holds access tokens and is
  never opened for records; only the user's **Import keys from instawow** reads it (see Source
  keys).
- **Wago App** (`read_wago_app`, #147): an Electron app with its data in
  `~/Library/Application Support/wago-app`. Its `config.json` is read **only** for
  `app-preferences-storage.state.gameInstallation`: `wowPath` (the WoW folder) and
  `gameVersionPaths` (per-version folders; seen empty, so only string values are used). Its
  records aren't there: it writes a `.wago` file into each addon folder it installs,
  `{"version":"v20.52","addonId":"xZKxjQNk"}`. The importer reads that file (capped at 4 KiB) in
  every addon folder of each game version folder (`_retail_`, `_classic_era_`, …) under
  `wowPath`. Folders sharing a Wago ID are one addon, named after the shortest folder. A `.wago`
  file that doesn't parse, or whose ID isn't alphanumeric, is skipped. Its cookies and browser
  storage are never opened.
- **CurseForge app** (`read_curseforge_app`, #146): Overwolf's standalone Electron build, with its
  data in `~/Library/Application Support/CurseForge`. Only
  `agent/GameInstances/AddonGameInstance.json` is read: a list of game installs (`gameTypeID` 1 is
  WoW; `installPath` is the game version folder) with their `installedAddons`. Each gives
  `addonID` (the CurseForge project ID), `name`, `webSiteURL`, `preferenceReleaseType` (1
  release, 2 beta, 3 alpha; the install's when unset) and `installedFile.modules[].foldername`.
  `installSource` 4 marks addons the app installed and 0 addons it recognised; both count, but
  `isFuzzyMatch` records (guesses) are skipped. The file also lists every file path and download
  URL, so it's large (about 4.6 MB for 24 addons; capped at 512 MiB). Those fields are skipped
  while parsing and never kept (hard rule 6, and CurseForge's terms on caching API data). The app
  registers only the game versions it detects itself; others simply have no records.
- **CurseBreaker** (`read_cursebreaker`, #201): a terminal app run from the WoW folder. Its
  records are in each game version folder, in `WTF/CurseBreaker.json` (builds before it moved
  the file wrote `<game version folder>/CurseBreaker.json`, read when the first is missing). Only
  the `Addons` list is deserialised: `Name`, `URL`, `Version`, `Directories` and `Development`
  (1 beta, 2 alpha; `true` in old files). The same file holds the user's Wago Addons
  (`WAAAPIKey`), WeakAuras (`WAAPIKey`) and GitHub (`GHAPIKey`) keys and account names. Those
  fields are skipped while parsing (serde's `IgnoredAny`), never kept, and can't reach an error:
  a format error gives only the line and column. Each entry is converted on its own, and one that
  doesn't parse is skipped. `URL` names the project: `https://addons.wago.io/addons/<slug>`
  (Wago, by slug), `…wowinterface.com/downloads/info<id>…` (the first digits after
  `/downloads/`), `https://github.com/<owner>/<repo>`, or the bare names `ElvUI` / `Tukui`
  (Tukui slugs). Entries CurseBreaker resolves through its own online configuration
  (`<name>:dev`) and sources it no longer supports (CurseForge, the old tukui.org pages,
  Townlong Yak) are skipped. Recorded folders must be plain addon folder names, as the install
  crate's `is_folder_name` checks (not `.`, `..` or hidden, no separators), with no control
  characters; others are dropped. Nothing in `WTF` is ever written.
- **LemonUp** (`read_lemonup`, #238): a terminal app; on macOS its data is in
  `~/Library/Application Support/org.archcorsair.lemonup`. Each profile manages one AddOns
  folder: the default profile's `state.sqlite` is in that folder, the others' in
  `profiles/<name>/state.sqlite`. Each database is **copied** with its write-ahead log and read
  there (`open_copy`, shared with instawow), since LemonUp may be running. Only `PRAGMA
  user_version` 6 is read; another version is refused with a clear error. The AddOns folder is
  `lemonup_meta.bound_addon_dir`, which gives the game version folder. A profile without it (a
  database no current LemonUp has opened) is skipped: its folder is otherwise only in the
  profile's `config.toml`, and `config.toml` and `shared.toml` hold the user's Wago key and
  GitHub token, so they're **never opened**. From `addons`, rows whose `source` is `github`,
  `wowinterface`, `wago` or `tukui` are read (`manual` and values this version doesn't know are
  skipped): `folder` plus `owned_folders[].name` (folder names checked as for CurseBreaker),
  `source_url` for the project (GitHub `owner/repo`, the WoWInterface ID, the Wago slug or ID from
  `https://addons.wago.io/addons/<x>`, the Tukui slug from `https://tukui.org/<slug>`),
  `source_name` (else `name`) for the name, and `version`, or `release_tag` for a GitHub release
  install (no `git_commit`). LemonUp keeps no channel per addon. Every column is read as optional
  text, and a row that doesn't fit is skipped.

Records become `MatchedBy::Imported` evidence:

- **High** when the record is about the addon: its name equals the title or contains the main
  folder's name.
- **Low** when it merely lists the folder inside another addon's package.

CurseForge IDs are looked up like any other. Wago and other IDs keep the recorded name and a
source link, so enabling the source later needs no re-matching.

**Slugs:** some managers record a project by slug, not ID (CurseBreaker's and LemonUp's Wago and Tukui pages, `ElvUI`).
Those go in `ImportedRecord::slugs`. During a check, and only for records covering an installed
addon's main folder, the source resolves them to its project: Wago by `GET
/api/external/addons/{slug}` (the endpoint the managers use themselves; a slug a found project's
page already names costs no request), and Tukui from its cached list. Only sources that are on
are asked, each with the user's own key. A slug that doesn't resolve is dropped, like an unknown
CurseForge ID, so a slug never becomes a stored project ID. Wago's ID check allows `-` and `_`
for this, and still refuses anything else (`/`, `.`, `%`, whitespace, non-ASCII). Records WowUp couldn't attribute
(`Unknown`) and unsupported providers (WowUp Hub) are skipped; TukUI records map to Tukui. A manager whose files can't
be read is reported, and the others still count. Other managers follow (#145).

Run it against a real install with the opt-in `live_matching` test (see [Testing](testing.md)).

## Installing

`addonium-install` installs a release over an addon's folders atomically (ADR-0013). The app's
entry points are `install(downloader, plan, progress)` and `recover(addons_dir)`.

1. **Download** with `addonium_sources::download::Downloader`, never a source client. It allows
   HTTPS only (redirects included), counts bytes as they arrive against a cap, and leaves URLs
   out of error messages. It sends no key, except Wago's: `Wago::download_auth` gives a
   `DownloadAuth` that goes only to Wago's own origin. Redirects are followed one hop at a time
   to enforce that. The file goes to `AddOns/.addonium/<op>/download.zip`.
2. **Verify** the size and hash the source lists. `Release` carries `size` and `hash`:
   CurseForge's `fileLength` and SHA-1, GitHub's asset `size` and `sha256:` digest.
3. **Extract** into `new/`:
   - Absolute paths, `..`, symlinks, and names that differ only in case are refused.
   - Entries and unpacked bytes are capped.
   - Every top-level folder must hold its own TOC. One wrapper folder is unwrapped.
   - Loose files, `__MACOSX` and dot-folders are dropped.
4. **Refuse what doesn't fit:** a release without the addon's main folder (or, when it has no
   main folder, sharing none of its folders) is probably another addon, and stops the install.
   **Folders the release no longer has** stop the install with `WouldRemove`, before the
   download when the source lists the release's modules, unless `Plan::remove_dropped`. The
   app sets that when the user agreed, or when an install record from the same source and
   project lists every current folder (Addonium installed them, so a dropped folder is the
   author's change). Then they're left out of the swap and moved to the Trash afterwards
   (`Installed::dropped`; `left_in_place` if the Trash refused). After an update,
   `Store::keep_group_members` forgets group members the release doesn't ship. **Refuse conflicts:** a release
   folder that already exists in AddOns but isn't one of the addon's current folders stops the
   install. A process-wide lock is held from this check
   through the swap, so two installs running at once can't both claim a free folder. Downloads
   and extraction stay parallel. Folders are compared by identity on disk (device
   and inode), not by name, because macOS volumes ignore case and Unicode normalisation.
5. **Swap** under `journal.json`:
   - The journal is written to a temporary file, synced, renamed into place, and then the
     operation folder and `.addonium` are synced, all before the first move. After a power loss,
     a moved folder always has a complete journal saying where it came from.
   - The addon's current folders, and existing folders the release also has, move to `old/`.
   - The release's folders move in.
   - An error undoes the moves in reverse.
6. **Receipt:** with `Plan::origin` (the app always sets it), a receipt of the finished swap is
   written after the last move and before the commit; see below.
7. **Commit** by deleting the journal (synced), then **clean up** the operation folder. Nothing
   leaves or is deleted from `old/` before the commit. `Operation::discard` never deletes an
   uncommitted operation whose `old/` still holds folders (an undo that couldn't move them all
   back): `recover` puts them back at the next start. Then read the main folder's `## Version`
   (`Installed`).
   The main folder is the current one if it's still there, otherwise the folder the others are
   named after.

**Updating** (#25) joins these pieces:
- `addonium_matching::update::update_addons` takes each addon's confirmed mapping, fetches its
  releases, picks the newest on its channel and runs `install`, three at a time.
- The Tauri command `update_addons` wraps it:
  1. Refuses unconfirmed addons, and locally modified ones the user didn't agree to overwrite.
     It also looks again at each addon Addonium installed, since the files may have changed
     after the check (`changed_since_install`, #215): if the TOC still shows the recorded
     version but the folders don't pass `unchanged_since_install`, the addon is refused the
     same way and this session's review becomes *modified locally*, so the UI asks first.
  2. Backs up `WTF` once, if backups are on. A failed backup stops the batch.
  3. Records each update with `Store::record_install` as soon as its folders are swapped, through
     the `on_done` callback of `update_addons`, while the rest of the batch continues (#217). A
     renamed main folder takes its mapping along. Then it deletes the install's receipt.
  4. Marks this session's review as up to date.
- Checks then treat a recorded install as the files' release while the TOC version matches
  and the folders are unchanged since the install (`CheckScope::installed`,
  `CheckAddon::matches_installed_record`, the same test as `unchanged_since_install`, confirmed
  or not). This is the only exact release evidence WoWInterface, GitHub and Tukui have. When
  the TOC version matches but the folders changed, and no fingerprint names a release, the
  addon is *modified locally* instead (#215): the version alone would hide an edit. A
  different TOC version leaves the local state unknown, compared by version number.
- `recover` runs over every game version on a background thread at startup, followed by the
  receipts (below).

**Install receipts** (`receipt`, #217) keep the database in step with the disk when the app stops
between a swap and its record, or the record fails:
- `swap` writes `AddOns/.addonium/receipts/<op>.json` after the last move and before the commit:
  temp file, synced, renamed, folder synced. A failure writing it undoes the swap like any other.
- It holds exactly what `record_update` needs, nothing more: the addon before and after (main
  folder), source, project and release IDs, version, folders, TOC version, install time, and
  whether it was a rollback. No URLs or other source API data (ADR-0010), no keys.
- `Plan::origin` / `restore_kept`'s `origin` (addon, source, project, rollback) asks for one;
  `Installed::receipt` names it. The app deletes it once the record commits
  (`record_and_settle`). Every path that replaces folders and records goes through it: updates,
  rollbacks by download, and rollbacks from a kept copy, including the keep step after them.
- `recover` deletes the receipt of a swap it undoes. `receipt::pending` never returns a receipt
  whose operation still has a journal (an uncommitted swap).
- At startup, after `recover`, `receipt::apply_pending` hands each leftover receipt to
  `record_update` and deletes it once recorded; one that fails stays for the next start. Corrupt
  receipts are deleted (they hold no addon files).
- Recording the same receipt twice changes nothing: `Store::record_install` keeps the previous
  release for the same release, and finds the record under its new name after a rename.

**Rolling back** (#23, spec §6.2) puts back the release Addonium installed before the current
one: from a kept copy if there is one (#177, ADR-0014), otherwise downloaded again (ADR-0013).
For an addon's first update, the replaced release is the one matching proved the files were
exactly (`LocalState::Release`, a CurseForge fingerprint or a Wago hash). The review keeps it in
the backend-only `AddonReview::exact_release`. `update_addons` keeps a copy of it when the source
is set to keep previous versions, and `record_update` passes it to `Store::record_install` when
its source and project are the confirmed ones. Likely and modified-locally matches have none, so
they offer no rollback (#248).
- `addonium_matching::update::roll_back` shares `update_addons`' install path. It fetches the
  confirmed source's releases fresh and picks the one whose ID is the record's
  `previous_release_id`, on any channel. If the source no longer lists it, the result is
  "{source} no longer offers {version}" and nothing is downloaded. A release without a download
  URL is refused as withheld (hard rule 6). Wago lists only the newest release per channel, and
  WoWInterface and Tukui only the current one, so there a rollback usually finds nothing.
- The Tauri command `rollback_targets` lists the installed records that have a previous release
  and whose source and project equal the addon's confirmed mapping; the UI shows **Roll back to
  {version}** for those. It asks no source.
- The Tauri command `roll_back_addon` (one addon) applies the update rules: the modified-locally
  consent, `remove_dropped` (granted when the record lists every current folder, otherwise by the
  user), and the `WTF` backup first. Then it records through `record_update`.
  `Store::record_install` makes the rolled-back-from release the new `previous`, so rolling back
  again goes forward. `AddonReview::mark_rolled_back` compares the version with the latest release,
  so a newer one shows as an update again.

**Kept previous versions** (#177, ADR-0014), for sources that don't list older releases
(`setup::lists_older_releases` is false for Wago, WoWInterface and Tukui):
- The setting `sources.keepPrevious` (`Store::keep_previous_sources`) lists the sources whose addons
  keep their previous version. `SourceState::keep_previous` is `None` for sources that don't need
  it. `set_source_keep_previous` turns it off by deleting that source's kept copies in every game
  version (`keep::forget_source`). `kept_previous_bytes` sums their size for the setting.
- `addonium_install::keep` manages `AddOns/.addonium-previous/<addon>/` (`folders/` and
  `kept.json` with a `KeptRelease`). `update_addons` sets `UpdateItem::keep` / `Plan::keep` to the
  install record's release when the source is kept and the record lists every current folder.
  Dropped folders then join the swap. After it, `set_aside` deletes the journal (commit) and
  renames `old/` into a temporary kept folder, then into place (`Installed::kept`,
  `kept_dropped`). If that fails, dropped folders go to the Trash as before.
- `roll_back` first looks for a kept copy matching the record's previous release and calls
  `restore_kept`: under the swap lock, it takes the kept folders into a staging `new/`, refuses a
  conflict with another addon (giving the copy back), swaps, and keeps the replaced version in
  turn. No source is asked. `rollback_targets` offers rollback only where it can work: the source
  lists older releases, or a matching kept copy exists. Removing an addon deletes its kept copy.

**Addons in one download** (#159): the scan groups folders from TOCs alone, so folders named
only in `## OptionalDeps` (Questie's `QuestieDB`, `QuestieTrace`) start as addons of their own.
`addonium_matching::release_groups` reads exact (Certain) matches. A release whose modules
cover other addons entirely makes them one group: each folder must be listed with the installed
folder's CurseForge fingerprint or Wago hash (`Module::wago_hash`, from Wago's match results),
never by name alone, and no member may declare another project for the source. The root is the
addon declaring the matched project. Groups sharing a root merge. An addon claimed by
different roots stays alone, so groups never chain across projects. `check_addons` stores the groups
(`addon_group`, schema 8) through `Store::remember_group`, which drops the members' own mappings,
installed records and ignore choices. It then reports `regrouped` so the UI reads the list
again. Every command reads the scan through `grouped_scan`, which merges stored groups and the
folders of each installed record with `AddonScan::merge_into`.

**Missing dependencies** (#242): `scan_addons` gives each `InstalledAddon` its
`required_dependencies`: `Toc::dependencies` (`## Dependencies` and `## RequiredDeps`) of every
folder's chosen TOC, main folder first, minus the addon's own folders, each once
(case-insensitive, first spelling kept). `AddonScan::refresh_missing_dependencies` then fills
`missing_dependencies`: those with no folder of that name in the game version's `AddOns`,
compared case-insensitively against every addon's folders (ignored ones too) and the unloadable
folders. `Blizzard_*` names are never missing: those addons ship inside the game. Merging only
moves folders between addons, so `merge_into` re-adds the member's dependencies to the root
(dropping the root's new folders) and refreshes the missing ones. All of this comes from local
TOCs; nothing is fetched. The UI shows the missing ones in the details and, for addons that
aren't ignored, a *Missing dependency* tag. Installing them comes later (#207).

**Removing** (`remove`, #25) moves an addon's folders to the Trash, one by one, straight from
`AddOns`, so Finder's Put Back restores them where they were. Folder names are checked first:
plain names of existing entries only, and a link goes to the Trash, not its target. Nothing moves
unless every check passes. Moving several items to the Trash can't be atomic, so a failure part
way names the folders already there. `to_trash` uses `NSFileManager trashItemAtURL` (objc2,
without `unsafe`). Other platforms report it as unsupported for now. The command `remove_addon`
backs up `WTF` first when backups are on, then `Store::forget_addon` drops the addon's mappings,
installed record and ignore choice.

**WTF backups** (`backup`, #24) are taken before each batch of addon changes when the
`backups` preference is on:
- One zip per backup, at `<backup folder>/<game folder>/WTF-<UTC time>.zip`. The backup folder
  is the user's choice, or `<app data>/backups/` by default.
- Written to `….zip.partial`, synced, then renamed. A leftover partial file never counts as a
  backup and is removed by the next backup.
- After each backup, only the newest `backups_keep` are kept. Other files in the folder are left
  alone.
- Symbolic links inside `WTF` are skipped, never followed. `WTF` itself is only read.
- `backup::find` looks a backup up by file name among the ones `list` returns, so a name from the
  UI can't point anywhere else.

**Restoring a WTF backup** (`restore`, #195) happens only when the user chooses **Restore…** in
Settings → Backups & sync and confirms they have quit the game. There is no game-running detection
yet, so the confirmation asks them to quit it first. The command `restore_wtf_backup` takes a game
folder and a backup file name (as `wtf_backups` lists them) and calls `restore::restore_wtf`,
which holds `backup::WTF_LOCK` (also taken by every backup) throughout:
1. `restore::recover` finishes or undoes an earlier interrupted restore.
2. Refused before anything changes:
   - a `WTF` that is a symbolic link (`WtfIsLink`): swapping it would replace the player's link
     with a plain folder;
   - a `WTF` with a link anywhere inside it (`WtfHasLinks`): backups skip links, so the restore
     would drop it;
   - a backup folder inside `WTF` or the staging folder (`BackupInsideWtf`): it would be moved
     away with the previous `WTF`. Plain backups refuse such a folder too, since the zip would
     include itself, and Settings refuses to pick a folder inside any `WTF`.
3. The backup's `WTF/` folder is extracted into `<game dir>/.addonium-restore/new/`, next to `WTF`
   and so on the same volume, by `extract::extract_folder`. It applies the addon archive checks
   (no absolute paths, `..` or symbolic links; capped entries and bytes; no names that differ only
   in case) and writes nothing outside `WTF/`. A refusal is `BadBackup`. The extracted files and
   folders are synced to disk.
4. The current `WTF` is backed up (`backup::take_locked`), whether or not the `backups`
   preference is on. Older backups are rotated out only after the restore succeeds, keeping the
   backup being restored even if it is the oldest, so failed attempts never cost backups.
   Every backup's folder is synced after the rename that saves it.
5. `WTF` is renamed to `.addonium-restore/old`, then `new` is renamed to `WTF`. If the second
   rename fails, `old` is renamed back. If that fails too, `old` stays in the staging, the error
   (`RestoreIncomplete`) says where, and recovery moves it back later.
6. The game folder is synced, then the staging folder, with the previous `WTF`, is deleted.

Until step 5, nothing touches `WTF`; a failure only deletes the staging. `restore::recover` also
runs at startup for every game version. With both `old/` and `new/` in the staging, the app
stopped between the two renames, so `old/` goes back to `WTF`. With `old/` but no `new/`, the
restore finished and only its cleanup was cut short. If a new `WTF` appeared while the previous
one is still in `old/`, recovery changes nothing and reports it, rather than replace either. Tests
inject a failure or a simulated crash at every step and check that `WTF` is byte-identical
afterwards (after `recover`, for crashes), or is the backup once the swap has happened.

`recover` runs at startup and returns a `Recovery`: how many swaps it undid, and the operation
folders it left alone (#216):
- Operations with a journal get their `old/` folders moved back, and release folders that didn't
  exist before are removed.
- Operations without a journal and with `old/` absent or empty never started swapping and are
  deleted.
- Everything else is left untouched and listed in `Recovery::left_alone`, because its `old/` may
  hold the only copy of the previous version:
  - a journal that exists but can't be read or isn't valid JSON;
  - a journal naming anything but a plain folder name (empty, hidden, or with a path separator),
    which is corrupt or was edited, so recovery never acts outside AddOns;
  - no journal while `old/` holds folders. This is also what a committed swap looks like when
    the app stopped before its cleanup finished; the new version is then in place, and the
    leftover is the replaced version.
- The app shows the left-alone folders in a dialog, saying the addons work as they are and that
  a missing addon's folder can be copied back from there.

Tests inject a failure or a simulated crash at every step and check that the old folders are
byte-identical afterwards (after `recover`, for crashes).

### Installing a new addon

Finding and installing addons that aren't installed yet (#253):

- **Searching.** `search_addons` asks every enabled source that can search, at once
  (`addonium_matching::find::search`; GitHub can't, ADR-0012), for the game version's client
  family, with the user's keys. `find::merge` makes addons of the results. Projects with the
  same name (letters and digits, case ignored) and an author in common, or no author named, are
  one addon with an offer per source. Results take turns by rank, sources in the user's order,
  so each source's best results come first. Each addon's offers follow the user's order. Its
  preselected source is the first that can deliver it, so a withheld CurseForge project offers
  the same addon from another source (hard rule 6). A result is marked installed when a mapping
  or this session's check names one of its projects.
- **Pasted links** (#208). `addonium_sources::link::parse` reads which source and project a
  link names from the link alone. It accepts https only, on the standard port, with no user
  name or password, and only these hosts: `curseforge.com/wow/addons/<slug>`,
  `addons.wago.io/addons/<id or slug>`, `wowinterface.com/downloads/info<id>…`,
  `download<id>…` or `fileinfo.php?id=<id>`, `github.com/<owner>/<repo>`,
  `gitlab.com/<group>[/<subgroup>…]/<project>` (ending at `/-/`), and `tukui.org/…/<slug>`.
  Anything else gets an explanation, and nothing
  is fetched. `find_link` then asks only the link's source, if it's on
  (`find::from_link`; a CurseForge slug goes through `Curseforge::project_by_slug`). When
  CurseForge withholds the project, the other sources are searched for it by name, and
  `find::linked` keeps only that addon. The link's source is preselected when it can deliver.
  The result goes through the same session record as a search, so Install accepts it.
- **Session record.** The app keeps the projects a search returned, per game version, in
  memory (`FoundProjects`, ADR-0010). `install_addon` accepts only those, and `addon_logo`
  fetches only their logo URLs (`logo::fetch`), once per session.
- **Installing.** `update::install_new` installs the project's newest stable release into empty
  folders, through the same path as an update (download, verify, extract, atomic swap,
  ADR-0013). Release folders already in `AddOns` stop it (`InstallError::Conflict`), and nothing
  changes. `WTF` isn't backed up, since a new addon changes no saved settings. Its receipt says
  `new` and names the new main folder, so recording it, now or after an interruption, also
  confirms its source with `matched_by = user`. The result lists the required folders that
  aren't installed.

## Source keys

API keys for sources (CurseForge, Wago, GitHub) live **only in the operating system's credential
store** (hard rule 5). On macOS that's the login Keychain: service `app.addonium.addonium`, one
item holding every source's key (account `source-keys`).

- `addonium-sources` has a `SecretStore` trait with a `KeychainStore` (macOS, via `keyring-core` and
  `apple-native-keyring-store`) and a `MemoryStore` for tests. Windows and Linux add their own stores
  later (ADR-0006).
- Keys are `Secret`s (ADR-0010): never printed, logged, serialised or returned to the UI. The UI
  can only ask whether a key is set.
- Pasted keys are trimmed and validated (not empty, no inner whitespace or control characters,
  bounded length) before they touch the Keychain.
- **All source keys share one Keychain item** (account `source-keys`, a JSON map from source to
  key). `BundledStore` holds this logic over a `Vault` (the Keychain item), so it's tested
  without the real Keychain.
- **The Keychain is read only when a key is needed** for something the user asked for or
  switched on (`setup::key_for`, for example when checking sources). It's read once, then kept
  in memory for the rest of that session.
- **Listing and toggling sources never touch the Keychain.** Whether a source has a key is
  recorded in the settings (`sources.keysStored`; the fact only, never the key). `setup::states`
  and `setup::set_enabled` don't even receive the secret store. If a key was deleted outside
  Addonium, `key_for` finds it missing and corrects the record.
- Saving or removing a key rewrites the shared item, so it can prompt. That only happens when the
  user clicks Verify or Remove key.
- **Healing at launch:** `setup::reconcile` turns off any source that needs a key but has none
  recorded (left by an older version, or after a failed save). The UI shows a toast per source.
  It compares settings only, without reading the Keychain. A key deleted *outside* Addonium is
  noticed by `key_for` the next time the key is needed.
- **Permission prompts in development:** "Always Allow" is tied to the app's code signature. Each
  rebuild of the unsigned dev binary counts as a new app, so the prompt returns after rebuilds.
  Release builds are signed and keep their identity across updates.
- **Importing keys from instawow** (#152) happens only when the user clicks **Import keys** in
  the sources step or Settings, after a panel says which file is read. `import::instawow_keys`
  deserialises only `access_tokens` (`cfcore`, `wago_addons`, `github`) and wraps each value in a
  `Secret` at once. Its parse errors never quote the file, since serde's messages can contain
  values. `setup::check_imported_keys` skips sources that already have a key and verifies the
  rest like a pasted key (one request each). The command stores the verified keys with
  `save_key`. The UI gets a `KeyImportOutcome` per source (imported, kept, rejected with the
  redacted explanation, missing), never a key.
- Inspect or remove the item with Keychain Access, or with
  `security find-generic-password -s app.addonium.addonium -a source-keys`.

## Onboarding

First-run setup (spec §5) is `ui/src/lib/Onboarding.svelte`. `App.svelte` shows it until
`onboarding.completed` is set, and **Settings → Run setup again** clears that.

- **Steps:** Welcome, Sources, Games (`GamesStep`), Import (`ImportStep`), Preferences, Finish.
  Matching and confirmation happen afterwards, in the Addons pane.
- **Progress:** the current step's ID is saved (`onboarding.step`), so quitting mid-way resumes
  there.
- **Added installs:** install roots outside the default location are stored in `installs.extra`.
  `add_install` accepts the root, a game-version folder or an app inside it
  (`addonium_launcher::install_root_for`), and discovery includes them from then on.
- **Duplicate game versions (#220):** commands, the database, caches and backups identify a game
  version by its folder alone, so only one `_retail_` can be managed until #224 adds an install id.
  `discover_all` runs `addonium_core::set_aside_duplicates`: the first copy of each folder that
  isn't a leftover (default locations first, then added installs in order) stays in
  `game_versions`, and the others move to the install's `ignored_versions`, which `GamesStep`
  lists as ignored. `add_install` refuses a new root with `addonium_core::check_new_install` when
  one of its non-leftover versions is already managed elsewhere; leftovers never conflict.
- **Import:** nothing is read from other managers' folders until the user allows it (#129).
    - The step first shows `known_managers`: names and locations from
      `import::Manager::location`, computed without touching the disk.
    - **Allow** calls `import_summary`, which runs `detect` and reads only the found managers'
      addon lists and install locations. It ends either in the summary with the
      use-these-records toggle, or in an empty state.
    - Managers found but unreadable come back in `ImportSummary.failures` (#221), listed as
      *Couldn't read*. `import::explain` turns the `ImportError` into an `ImportFailure`: plain
      reason and advice, no paths or raw error text. An instawow database whose `user_version`
      isn't the supported one is `ImportError::UnsupportedVersion`, so newer and older databases
      get different advice. Checks (`check_addons`) return the same failures from `records_for`
      in `AddonCheck.import_failures`, separate from source failures, and the Addons pane toasts
      them.
    - **Skip** (the footer button until the user has looked) sets `import.useRecords` to off.
      That setting stores the user's choice for matching.
- **Sources step:** `SourceSetup.svelte`, also used in Settings. It calls the source commands, whose
  logic is in `addonium_sources::setup`:
    - **Save key:** validate, verify with one request, then store in the Keychain and enable.
    - **Remove key**, enable or disable, and reorder.
  The UI only receives `SourceState` (enabled, needs a key, has a key), never a key.
- **Help links:** `open_help` opens only a fixed list of pages, where each source's keys are made.

## Security posture of the shell

- **Capabilities:** the main window gets only what the UI needs
  (`src-tauri/capabilities/default.json`). The app's own commands need no permissions. Add
  permissions only when a feature needs them, and say why in the PR.
    - `core:window:allow-start-dragging` and `core:window:allow-internal-toggle-maximize` let the
      unified title bar's drag region move the window and zoom it on double-click.
    - `core:event:allow-listen` and `core:event:allow-unlisten` let the UI hear the menu bar's
      `open-settings` event and stop listening (see **Menu bar** below). Tauri can't narrow
      listening to one event name, but Addonium emits no other events of its own. Only the
      backend emits, so the UI has no `allow-emit`: it can't send events to the backend or to
      other windows.
- **Menu bar** (`src-tauri/src/menu.rs`): on macOS Addonium replaces Tauri's default menu with its
  own. It adds **Settings…** (⌘,) right after About in the app menu, and Show All after Hide
  Others. Edit, View, Window and Help keep the default's items, so copy, paste and select all
  keep working in text fields. The default's File menu held only Close Window (⌘W), which is
  also in Window, so it is left out.
  Choosing Settings… emits `open-settings` to the `main` window only. `App.svelte` listens through
  `onMenuSettings` in `api.ts` and opens the Settings pane, but not during setup. The menu owns
  the ⌘, shortcut, so the UI has no keyboard handler for it. Windows and Linux have no menu bar,
  as before: Tauri adds no default menu there, and an in-window menu bar would clash with the
  unified title bar. Settings stays in the sidebar on every platform. The port decides on a menu
  and a Ctrl+, shortcut for those platforms.
- **Window chrome:** macOS unified title bar (`titleBarStyle: "Overlay"`, title text hidden). The
  traffic lights sit over the sidebar, and the window title stays "Addonium" for Mission Control
  and the Window menu.
- **Unsafe code:** `unsafe_code = "forbid"` across the workspace (`[workspace.lints]`).
  Exceptions need an ADR.
- **Network:** the app makes no network calls at startup unless the user turned on a setting that
  asks for one: the automatic app update check (at most once a day) or the addon check at
  startup (#235). Each request must trace back to a user action or an explicitly chosen setting
  (hard rule 8).

## App identity

- Product name **Addonium**, bundle identifier **`app.addonium.addonium`**. Don't change it after
  the first release: the data directory and Keychain entries depend on it.
- Apple Silicon only (`aarch64-apple-darwin`), minimum macOS 13.
- The version comes from the workspace `Cargo.toml` (`[workspace.package] version`). Tauri reads it
  from the `addonium` crate, so there's one place to bump.
