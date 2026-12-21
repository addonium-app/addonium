# ADR-0016: Syncing the setup between computers

- **Status:** Proposed
- **Date:** 2026-12-21

## Context
ADR-0003 settled the shape of sync: the live database stays local, each machine writes its own
JSON snapshot into a folder the user chose, and another machine imports one, follows it, and
resyncs in Mirror or Merge mode. It left the details open. The Sync and importers milestone
(#258) needs them settled before code, because the file format is a promise to every later
version of Addonium, and to other computers running older ones.

Forces at play:

- **Hard rules.** Keys never leave the keychain (5). Nothing is sent anywhere that the user
  didn't ask for (4, 8). Writes are atomic (7). `WTF` changes only on an explicit action
  (ADR-0015). Source API data is never stored (ADR-0010).
- **Cloud clients are not file systems.** Dropbox, iCloud Drive, OneDrive and Syncthing copy files
  at their own pace, may deliver a file before it's complete, keep "conflicted copies", and may
  leave placeholders for files that aren't downloaded yet.
- **Anyone who can write to the folder can plant a file.** That includes a shared folder, a
  compromised cloud account, or a corrupted sync.
- **The Addon lifecycle milestone runs in parallel** (#257) and is still adding state: which game
  versions the startup check covers (#254) and addons installed from search (#253). The format
  must take them later without a breaking change.
- **0.1.5 ships from `main` while sync is half-built.**

What exists today: a random machine ID in the local database (`machine.id`), the sync folder
preference, and removing this machine's own file (`addonium-core::sync`). Game versions are
identified everywhere by their folder name alone (#224), such as `_retail_`.

## Decision
This ADR extends ADR-0003; it doesn't replace it.

### 1. One file per machine, versioned
- Each machine writes **only its own file**, `state-<machine id>.json`, in the sync folder's top
  level. It never edits, renames or rewrites another machine's file. The one exception is an
  explicit **Forget** (section 4).
- The file is UTF-8 JSON with `format: "addonium-state"` and an integer **`schemaVersion`**,
  starting at 1. It is a major version:
    - **Adding** an optional field doesn't change it. Readers ignore fields they don't know, and
      missing optional fields take their documented default.
    - **Removing, renaming or changing the meaning** of a field bumps it. A reader refuses a file
      with a higher `schemaVersion` than it knows, and says so: "This file was written by a newer
      Addonium. Update Addonium on this computer to use it." Readers keep reading every older
      version they know, converting it in memory.
- `writtenBy` (the Addonium version) and `updatedAt` (UTC) are for display only. Clocks on two
  machines can disagree, so nothing compares times across machines.
- **Writing** follows hard rule 7: write `.state-<id>.json.<random>.tmp` in the same folder, flush
  it to disk, rename it over the real name, then flush the folder. Leftover temporary files of
  this machine are removed at the next write. The file is written a few seconds after a change
  settles (debounced) and on a clean exit, and **only when its bytes would change**, so an idle
  machine doesn't make the cloud client upload anything.
- **Reading** accepts only exact names `state-<uuid>.json` that are regular files (never a link or
  a folder), and only when `machine.id` inside matches the name. Everything else is ignored:
  temporary files, dot files, and conflicted copies (Dropbox's "… conflicted copy …", iCloud's
  "… 2", OneDrive's "…-<computer name>": these patterns are a guess, to be checked in #34).
- **A partly synced file** fails to parse as a whole JSON document, because the closing brace
  comes last. It's shown as "Still syncing, or damaged", never half-read. Placeholders for files
  the cloud client hasn't downloaded yet (iCloud's `.icloud` files on older macOS, "online-only"
  files elsewhere) are shown the same way. How each client behaves on reading a placeholder is a
  guess, to be checked in #34.

### 2. What a snapshot contains
```json
{
  "format": "addonium-state",
  "schemaVersion": 1,
  "writtenBy": "0.1.6",
  "updatedAt": "2026-12-21T10:00:00Z",
  "machine": { "id": "0f8fad5b-d9cb-469f-a165-70867728950e", "label": "Study Mac", "os": "macos" },
  "settings": {
    "sourceOrder": ["tukui", "curseforge", "wago", "wowinterface", "github", "gitlab"],
    "enabledSources": ["curseforge", "wago", "wowinterface", "github"],
    "keepPreviousSources": ["wago"]
  },
  "gameVersions": [
    {
      "folder": "_retail_",
      "product": "wow",
      "addons": [
        {
          "addon": "DBM-Core",
          "source": "curseforge",
          "projectId": "3358",
          "channel": "stable",
          "pinned": false,
          "ignored": null,
          "installed": { "releaseId": "1234567", "version": "11.0.30" }
        }
      ]
    }
  ]
}
```

- **Per game version:** each addon with a **confirmed** mapping: its main folder, source, project
  ID, channel, pin, explicit ignore choice (`null` is the default), and the release installed.
  Unconfirmed matches stay local. The installed release is user state already (ADR-0013), not
  source API data. It's used in the preview and to install a pinned addon's exact release.
- **Settings that travel:** source order, enabled sources, and which sources keep the previous
  version (ADR-0012, ADR-0014).
- **Machine:** ID, label and OS.
- **Never in a snapshot:**
    - keys, tokens, or even whether a source has a key (hard rule 5);
    - source API data: release lists, names, descriptions, URLs (ADR-0010);
    - `WTF` or SavedVariables (#132);
    - anything local to this machine: absolute paths, added installs, the backup and sync folder
      locations, folder hashes, addon groups, check times, onboarding progress, follow metadata;
    - preferences that turn on automatic network calls (app update check, startup check, check
      before launch). Hard rule 8 makes those a choice on each machine, so they're never
      imported;
    - the hostname. The label, which the user sees and can edit, replaces it.
- **Matching game versions across machines** uses the folder name (`_retail_`, `_classic_era_`,
  …). It is the same on every OS and in every install location, and is already the game
  version's identity everywhere else (#224). `product` is a sanity check: a mismatch is
  reported, not applied. A game version the importing machine doesn't have is reported, not
  failed.
- **Reserved for later, added without a version bump:**
    - `addons[].origin`: how the addon came to be installed, such as `"search"` (#253).
    - `gameVersions[].checkOnStart`: whether the startup check covers this game version (#254).
      It's applied only if this machine already has the startup check turned on; it never turns
      the check on.
    - `machine.publicKeys`: for #131, if its ADR chooses that design.
- The addon entry is defined once. The shareable addon list (#209) reuses it, without the
  machine, settings and installed release.

### 3. Machine identity
- **ID:** a random UUID v4, created on first use and kept in the local database (it exists
  already). It says nothing about the machine or the user.
- **Label:** defaults to the computer's name, editable in Settings, and exported. Renaming
  changes the label only; the ID and file name stay.
- **A copied database** (a cloned disk, Migration Assistant, or a backup restored onto other
  hardware) would make two machines share an ID. Two checks catch it:
    - **Hardware anchor.** The local database keeps a salted SHA-256 of the platform's machine
      identifier (`IOPlatformUUID` on macOS, `MachineGuid` on Windows, `/etc/machine-id` on
      Linux). It's never exported. If it differs at startup, Addonium asks **"Is this a new
      computer?"**. Yes gives it a new ID and label and stops following anything; No keeps the
      ID and updates the anchor (for example after a logic board replacement).
    - **Own-file guard.** The local database keeps the hash of the bytes this machine last wrote.
      If, before a write, its own file holds different bytes, another machine is writing as this
      one (or the cloud client restored an old copy). Addonium stops writing and asks: **become a
      new computer**, or **replace that file with this computer's setup**. It never overwrites
      silently. If its own file is simply missing, it writes it again.
- A backup restored onto the **same** hardware keeps its ID, which is correct: it is the same
  machine. The own-file guard catches the case where its file moved on in the meantime.

### 4. Import, follow and resync
- **Import** (Settings, and onboarding's "Restore from sync folder", #35): the user picks a
  machine from the files found, by label, OS, last updated and Addonium version. Files that can't
  be used are listed with the reason (newer format, still syncing or damaged, invalid).
- **The preview** is computed from the snapshot and local state alone, without any network
  call. Per game version it lists:
    - addons to install;
    - addons to update or change (source, channel, pin, ignore choice);
    - addons to remove (Mirror only);
    - what can't be done here: source not enabled or unknown to this version, game version
      missing;
    - addons modified locally, skipped by default (spec §5, step 9);
    - changed settings (source order, enabled sources). Sources that need a key are flagged
      "needs a key on this computer".

    Every row can be unticked.
- **Applying** saves the choices in the local database, then asks for **one confirmation** of the
  installs, updates and removals ("Install 12, update 3, remove 2"). They run through the normal
  pipeline: `WTF` backup, download, verify, atomic swap, rollback (ADR-0013, hard rules 7 and 8).
  Nothing is ever installed or removed without that confirmation. Source calls happen only then,
  with this machine's own keys.
- **Exact versions aren't synced.** Installs take the newest release on the addon's channel.
  Pinned addons are the exception: Addonium installs the snapshot's release when the source still
  offers it (as rollback does), and otherwise reports it and installs nothing.
- **Follow:** after an import, this machine remembers the source machine's ID, the hash of the file
  it imported, and what it imported. All of that stays local, so follow chains don't propagate.
  The Addons pane shows "Following: Study Mac (synced 2 days ago)" and **Resync**, with a badge
  when the followed file's bytes have changed. Addonium reads the folder at startup and when its
  window comes to the front; it **never resyncs by itself**.
- **Resync** shows the same preview, plus a warning listing local changes since the last import
  that it would undo.
    - **Mirror** (default) makes this machine's managed addons match the followed machine's,
      removing addons Addonium manages that the other machine doesn't have. It never removes
      addons Addonium doesn't manage, or ones modified locally.
    - **Merge** adds and updates, but never removes. Where both machines have an addon, the
      followed machine's choices win, and each such change is listed.
- **Forget a machine:** an explicit action with a confirmation. It removes that one exact file
  (a regular file whose name and contents carry that ID) and stops following it. The
  confirmation says the other computer writes its file again if it's still in use.
- **A followed file that disappears** is reported ("Study Mac's file is no longer in the sync
  folder"), with **Stop following**. Local addons are never touched because of it.

### 5. Privacy and safety
- The sync folder is the user's choice and the user's storage. Addonium only reads and writes
  local files in it; whatever the cloud client uploads is between the user and that service.
  Addonium itself sends nothing (hard rules 4 and 8).
- **A snapshot is untrusted input.** Parsing is strict and bounded:
    - files over 4 MiB are refused, and at most 64 machine files are listed;
    - at most 32 game versions per file, 2,000 addons per game version, and capped string
      lengths;
    - sources must be known values; project IDs must match the source's pattern; `addon` must be
      a single path component (no separators, `..`, control characters or NUL); `folder` must
      look like a game version folder;
    - labels are shown as plain text and stripped of control characters.

    A file that fails validation is refused as a whole, with the reason.
- **Nothing in a snapshot is executed or followed.** It holds no URLs, so downloads happen only
  by project ID from sources this machine has enabled. It holds no paths, so it can't point
  Addonium at a location on disk. Installs still refuse a release that would overwrite another
  addon's folder.
- **The worst a planted or corrupted file can do** is propose installing or removing real addons
  from supported sources. The user sees that in the preview, and nothing happens without their
  confirmation. Removals are limited to addons Addonium manages, after a `WTF` backup.
- **What it reveals:** anyone who can read the folder can see which addons each machine uses and
  its label. User docs say so (#36). Encrypting snapshots ties in with #131 and isn't part of
  format 1.

### 6. Hidden in release builds until complete
- The new sync commands (writing snapshots, listing machines, import, follow, resync, forget) are
  registered in the Tauri app only under `cfg(any(debug_assertions, feature = "sync-preview"))`.
  The `sync-preview` Cargo feature is off by default, so release builds don't contain them. A
  crafted call from the UI fails because the command doesn't exist.
- A `build_features` command tells the UI which features this build has. The UI shows sync
  controls only when it reports `sync`, so the UI and the backend can't disagree.
- The crates compile and are tested in every build; only the command layer is gated. Today's
  sync card (choose a folder, stop syncing, remove this machine's file) stays as it is.
- One PR removes the gate once #34, #35 and #36 are done.

### 7. Keys between machines
- Out of scope. Format 1 carries nothing about keys. Sharing keys (#131) needs its own ADR, which
  must narrowly amend hard rule 5. It may add `machine.publicKeys` (reserved above) or a separate
  file type; neither needs a new `schemaVersion`.

## Consequences
- Each file still has exactly one writer, so there's no merge logic in the file format. Conflicts
  exist only between this machine and the one it follows, and the preview resolves them with the
  user.
- The format can grow with the Addon lifecycle work without breaking older readers.
- Sync never surprises: no automatic installs, no automatic resync, and nothing that turns on
  network calls on another machine.
- Cost: a pinned addon whose release the source no longer offers can't be reproduced. Locally
  modified addons and sources without a key need the user's attention on each machine.
- Cost: clone detection reads a platform identifier, and stores it only as a salted hash.
- Implementation notes for #34: sync-confirmed mappings need a new `matched_by` value
  (`'synced'`), which is a database migration. Whichever stream merges second renumbers its
  migration (#258).

## Alternatives considered
- **A shared file, or the database in the folder:** rejected in ADR-0003 (conflicts, corruption).
- **Semantic versioning in the file (`1.2`):** a single major number plus "ignore unknown
  fields" says the same with less to get wrong.
- **A checksum field to detect partial files:** JSON has no canonical byte form, so it would need
  an envelope. A whole-document parse already catches truncation, the common case.
- **Hostname and OS to detect clones (spec draft):** hostnames change with networks on macOS, and
  a cloned disk keeps both. The hardware anchor plus the own-file guard catch both cases without
  exporting the hostname.
- **Carrying preferences:** importing an automatic check would turn on network calls on a machine
  where the user never chose them (hard rule 8).
- **Syncing exact versions:** turns every resync into a downgrade risk, and sources keep only some
  history. Channels and pins express what users want.
- **Hiding sync with `import.meta.env.DEV` in the UI only:** the backend commands would still ship
  and could be called. Gating the command layer is the single source of truth.

## Open questions
For the maintainer to answer on the pull request; the recommendation is what this ADR assumes.

1. **Should any preferences travel** (for example backup retention)? Recommendation: none in
   format 1; automatic checks never.
2. **Pinned addons:** install the exact pinned release, or the newest? Recommendation: the exact
   release, otherwise report and skip.
3. **Drop the hostname** from the snapshot and keep only the label? Recommendation: yes.
4. **Hardware anchor:** is reading the platform machine identifier, stored only as a salted hash,
   acceptable? Recommendation: yes.
5. **Mirror removals ticked by default?** Recommendation: yes, listed in their own group and counted
   in the confirmation.
6. **Forgetting another machine's file:** allowed? Recommendation: yes, with a confirmation.
7. **Importing enabled sources:** apply them, or only show them? Recommendation: apply, shown and
   tickable in the preview, with sources that need a key flagged.
