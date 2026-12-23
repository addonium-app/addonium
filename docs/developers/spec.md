# Product specification

Status: **Draft v0.1**. Owner: the maintainer. Changes go through a pull request and must keep ADRs consistent.

## 1. Problem

WoW players who use addons from several hosts have to run several managers. The WowUp builds for
CurseForge and Wago are separate, CurseBreaker has dropped CurseForge, and nothing combines them well.
On macOS the official Battle.net app and its Agent are also unreliable. The Agent often goes "alive but
non-functional" and has to be killed by hand.

## 2. Goals

- One client for **CurseForge, Wago Addons, WoWInterface, GitHub Releases, GitLab Releases and Tukui**, using the user's own API keys (ADR-0012).
- Reliable adoption of existing installs: discovery, grouping, matching, confirmation.
- Safe updates: atomic installs, rollback, WTF backup.
- A launcher pane that launches through Battle.net and shows patch status, with an Agent watchdog.
- A news pane with properly attributed feeds.
- Portable state: per-machine snapshots in a user-chosen sync folder, import and one-click resync.
- macOS first, on a stack that ports to Windows and Linux. **v1 targets Apple Silicon Macs only** (`aarch64-apple-darwin`). Intel Macs are not built or tested; supporting them would cost far more than it brings.

## 3. Non-goals

- Modifying game files, patching the game ourselves, or reimplementing Battle.net login.
- Running a server or proxy of any kind. (The static project website on GitHub Pages, which also serves the updater manifest, is not a server we operate. It processes no user data.)
- Hosting or mirroring addons.
- Telemetry or analytics.
- Mac App Store distribution.

## 4. Sources

| Source | Auth | Notes |
|---|---|---|
| CurseForge | User's own key from the CurseForge for Studios console (instant, self-service) | Respect `allowModDistribution`; batch fingerprint calls; back off on 429 |
| Wago Addons | User's own key (Wago Patreon supporters create one) | Match by folder hash; 60 requests per minute per account |
| WoWInterface | None | |
| GitHub Releases | Optional personal access token | Anonymous rate limit is 60 requests/hour |
| GitLab Releases | Optional personal access token (`read_api`) | gitlab.com only for now; anonymous rate limit is 60 requests/hour per IP |
| Tukui | None | ElvUI and Tukui, with Tukui staff's permission to use the API (ADR-0012) |

GitHub and GitLab install only files uploaded to a release, never the generated source archives, which are unpackaged. GitLab release files are links that may point anywhere: only https files on gitlab.com are downloaded, so downloads stay with the source the user turned on.

- At least one source must be enabled. There is no bias between sources. Source **order** is user-configurable and decides the preselected source when an addon exists on several. The default order for new setups is Tukui, CurseForge, Wago Addons, WoWInterface, GitHub Releases, GitLab Releases (ADR-0012). Existing setups keep theirs.
- **Availability comes before order.** A source can only be preselected if it can legally deliver the addon. Whether an addon may be distributed by third parties is the **author's** decision. When a source withholds it (CurseForge `allowModDistribution: false`, or no download URL), Addonium never works around that on the withholding source. Instead it honours the user's order among the remaining enabled sources that offer the same addon, and says why. Alternatives are found through the TOC project IDs for other sources, name search, and the withholding project's source link (CurseForge often lists a GitHub repository). If no enabled source can deliver the addon, show an explanatory state linking to the author's page. Fingerprint matching still identifies withheld addons, so update availability can be shown either way.
- Keys live in the macOS Keychain only. Onboarding copy says plainly: "this key is tied to your account; keep it private".
- A source failing (bad key, policy change, outage) degrades that source only.

## 5. First-run onboarding

1. **Sources step:** a sidebar lists the sources; clicking one shows instructions and a key field in the main pane, with a "Verify" button. Continue is enabled once at least one source is verified or enabled (WoWI, GitHub, GitLab and Tukui need no key). The user can reorder sources here.
2. **Restore option:** "Restore from sync folder" (see §10) as an alternative to discovery.
3. **Discovery:** find WoW installs (default `/Applications/World of Warcraft`, plus manual add). Detect game versions from `.build.info` / `.flavor.info`, not folder names alone. Support several installs and versions (retail, classic, classic era, anniversary/"forever", PTR, beta).
4. **Grouping:** group multi-folder addons into logical addons before matching.
5. **Adopt selection:** list discovered addons; all selected by default.
6. **Matching:** for each addon and game version: TOC IDs → fingerprints → name search. Show confidence.
7. **Mapping confirmation:** if an addon is available on several sources, show a dropdown with the highest-ordered source **that can deliver it** preselected (see §4, "Availability comes before order"). Mappings are **per game version**.
8. **Manual mapping:** unmatched addons get a search flow. The app downloads the chosen release and verifies the fingerprint against the installed files. If they differ, offer "replace with source version" or "keep local".
9. **Locally modified:** if the fingerprint matches no release, mark the addon "modified locally" and never overwrite it without confirmation.
10. **Preferences:** one step, everything changeable later in Settings:
    - **App updates:** whether Addonium may check for app updates automatically (opt-in: unchecked until the user ticks it, see §9). Installing an update always needs the user's confirmation.
    - **Addon updates:** whether to check for addon updates when Addonium starts (opt-in: unchecked). Off means checks only on request; installing always needs the user's action.
    - **Backups:** whether to back up `WTF` before changing addons (pre-selected on), and how many to keep (default 5).
    - **Sync folder:** optionally choose a folder for per-machine snapshots (§10).
11. Build the local state DB and enter the main UI.

## 6. Main UI: three panes

### 6.1 Launcher

- One card per installed game version: version/build, patch status, installed addon count, aggregate addon status (all current / updates available / errors), **Launch** button.
- Launch goes through Battle.net with `--exec="launch <product>"`, starting Battle.net hidden first if needed (`open -g -j -a Battle.net`).
- Optional (**opt-in**, Settings → Launcher): **check for addon updates before launching**. The check runs alongside the launch and never delays it; updates found are shown, never installed by themselves.
- Patch status and triggers come from the Blizzard Agent localhost API (undocumented; learn it by capturing Battle.net ↔ Agent traffic; isolate it behind a trait).
- **Agent watchdog:** health probe; when Agent doesn't respond, show **"Agent not responding — Restart Agent"**, never an endless spinner. Restart = kill Agent + restart Battle.net.

### 6.2 Addons

- Per game version list: name, source, installed version, latest version and its release date, last updated, status indicator, channel (stable/beta/alpha), pin, dependency warnings.
- Actions: update, update all (current game version), update all (all game versions), rollback to previous version, ignore, remove, change source/channel, pin.
- **Upload button** on rows whose TOC declares the upload action (post-v1; see integrator docs).
- Search and install new addons across enabled sources.
- Game-running awareness: updates are allowed but flagged "takes effect after /reload"; uploads are blocked.
- Before any update batch, back up `WTF` (rotating, configurable retention).
- **Rollback re-downloads** the previous release from the addon's mapped source where the source keeps release history (CurseForge, GitHub, GitLab), then verifies and swaps it in atomically like an update. By default nothing large is kept on disk: some addons are gigabytes of already-compressed audio. For sources that offer only their newest release (Wago, WoWInterface, Tukui), the user can turn on keeping the previous version, per source (ADR-0014). If the source no longer offers that release (removed, or withheld) and no copy was kept, the action explains why instead of failing. Decided with the maintainer, 2026-12-16 (#23), extended by ADR-0014.
- `WTF` is written only on an explicit user action, such as restoring a backup, always after backing it up and atomically (ADR-0015).
- In an addon's details: **Roll back to <previous version>**; later, a version list to pick older releases. Settings → Backups & sync: **Restore…** a `WTF` backup per game version.

### 6.3 News

- Feeds per game (retail / classic flavours), filterable.
- Candidate sources: Wowhead news and blue tracker RSS, Blizzard forums (Discourse `.rss`). Verify before relying on them.
- Show headline, short excerpt, source and date, and link out. **Never reproduce full articles.**

## 7. Installing and updating

- Download → verify (hash or size) → extract to temp → atomic swap of addon folders → record in DB (ADR-0013).
- Interrupted operations leave the previous version intact. Staging lives in `Interface/AddOns/.addonium/`, and a leftover swap is undone at the next start.
- A release that would overwrite another addon's folder is refused.
- Concurrent downloads with per-source rate limits.

## 8. Local state

- SQLite in the app data directory. Schema is versioned with migrations.
- Holds: installs, game versions, addons, folder groups, source mappings, channels, pins, ignored and locally-modified flags, what Addonium installed per addon (release, version, folders, previous release; ADR-0013), upload trust records, submission log, sync metadata. **No release cache:** source API data is never persisted (ADR-0010).

## 9. Self-update

- Tauri updater, with bundles signed by our own updater key (see ADR-0004 for distribution).
- **Automatic checks are a user setting**, chosen in onboarding (§5, step 10; **opt-in**, unchecked by default) and changeable in Settings. When on, the app checks at most once a day and fetches only `https://addonium.app/updates/latest.json`; nothing else is sent. **Check for updates…** is always available manually.
- **Installing is never automatic or in the background.** When an update is found, the user sees the new version and its release notes and chooses to install now or later. Download and install start only on that click.
- macOS builds are produced, signed and notarized on GitHub Actions' macOS runner (ADR-0011). Release artifacts (`.dmg`, updater bundles and their `.sig` files) are published on GitHub Releases (ADR-0007).
- The updater endpoint is **`https://addonium.app/updates/latest.json`**, compiled into the app (ADR-0008). The website build (`addonium-app/website`) generates it from the latest published GitHub Release. Publishing a release must trigger a website deploy; until then, updaters don't see the release. No release means no manifest (404), which the app treats as "no update".

## 10. Sync folder: per-machine snapshots

Details, limits and the file format are in [ADR-0016](adr/0016-sync-between-computers.md) (Proposed), which extends ADR-0003.

- The user picks a local folder (Dropbox, OneDrive, iCloud, Syncthing, …). **The live DB never goes there** (ADR-0003).
- Each machine writes only its own `state-<machine-uuid>.json`, atomically, debounced after changes and on clean exit, and only when its contents change. The file carries a `schemaVersion`; readers ignore unknown fields and refuse a newer major version with a clear message. A file that doesn't parse whole (still syncing, or damaged) is never half-read.
- Snapshot contents: per game version (matched across machines by folder name, such as `_retail_`), each addon with a confirmed mapping: source, project ID, channel, pin, ignore choice and installed release. Also source order, enabled sources, keep-previous sources, machine label, OS, `schemaVersion`, `updatedAt`.
- Snapshot excludes: install paths and anything else local to the machine, caches and source API data (ADR-0010), `WTF`, the hostname, preferences that turn on automatic network calls (hard rule 8), API keys and all secrets.
- **Machine identity:** a random UUID generated at first run, plus a user-editable label (default: the computer's name). If the database was copied to other hardware (clone or restore, detected through a locally stored hash of the platform's machine identifier), ask "Is this a new machine?" and regenerate the UUID. If this machine's own file holds bytes it didn't write, stop writing and ask.
- **Import:** point at the folder, choose a machine from a dropdown (label, OS, last updated). Preview (computed without network calls), then apply. Mapping is by game version; game versions missing locally are reported, not failed. Installs, updates and removals run through the normal pipeline after one confirmation; nothing is installed automatically.
- **Follow + resync:** after import, remember the source machine (stored locally, never exported). The UI shows "Following: Mac (synced 2 days ago)" and a **Resync** button, with a badge when the source file has changed since the last import. Resync shows a diff, warns about local changes since the last import, and offers **Mirror** (default; exact copy of managed addons, never removing unmanaged or locally modified ones) or **Merge** (keep local-only addons). Exact versions are not synced, except a pinned addon's release; mappings, channels and pins are, then a normal update runs.
- "Forget this machine" removes stale files. If a followed file disappears, say so clearly.
- Sync controls stay hidden in release builds until the feature is complete (ADR-0016).

## 11. Post-v1 wishlist

- User-triggered SavedVariables upload action (see integrator docs). An auto-upload allowlist only after feedback, opt-in per addon, bound to endpoint and file, and never while the game is running.
- Windows build (code signing via Azure Artifact Signing or an OV certificate), then Linux (Wine prefix discovery).
- Native cloud APIs for sync (app-folder scopes only), if users ask.
- WTF/SavedVariables sync, kept separate from state sync.

## 12. Open questions

- [x] App name: **Addonium**, bundle identifier `app.addonium.addonium`. Three components because Flathub (a likely Linux channel) requires at least three; macOS and Tauri would accept two.
- [x] sqlx vs rusqlite: rusqlite with bundled SQLite and our own migration runner ([ADR-0009](adr/0009-sqlite-library.md)).
- [x] Wago Addons fingerprint/match API capabilities. Verified (#91): `POST /api/external/addons/_match` takes folder names and hashes (MD5 over the same files as CurseForge's fingerprint) and returns the matched release, its modules, and the addon's CurseForge and WoWInterface IDs. See the developer architecture page.
- [ ] Exact Agent API surface on current macOS builds (capture before the Launcher milestone).
- [ ] Battle.net `--exec` behaviour on macOS (open -a args vs binary path).
- [ ] News feed sources and their terms.
