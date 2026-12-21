# ADR-0013: Atomic addon installs

- **Status:** Accepted (rollback storage partly superseded by [ADR-0014](0014-keep-previous-version-for-rollback.md))
- **Date:** 2026-12-20

## Context
Milestone M3 makes Addonium write to `Interface/AddOns` for the first time (#23). Constraints:

- Hard rule 7 requires atomic writes: write to temp, verify, rename.
- An interrupted install must leave the previous version intact (spec §7). That includes a crash,
  a full disk or the Mac sleeping mid-update.
- Hard rule 2: we write only inside `Interface/AddOns` and our own backup locations.
- One addon is often several folders (`DBM-Core`, `DBM-StatusBarTimers`, …), and a release may add,
  drop or rename folders.
- Rollback re-downloads the previous release; nothing large is kept on disk (spec §6.2, #23).
- Download URLs must not be stored (ADR-0010), and some carry tokens (Tukui).

## Decision
1. **Staging lives inside the AddOns folder**, in `Interface/AddOns/.addonium/<operation>/`, with
   `new/` (the extracted release), `old/` (the folders it replaces) and `journal.json`. Being on
   the same filesystem makes every move a `rename`, which is atomic. The scanner skips dot-folders,
   and WoW loads only `AddOns/<X>/<X>.toc`, so neither sees staging.
2. **Order of work:**
   1. Download to the operation folder.
   2. Verify size and hash when the source gives them: CurseForge's sha1, GitHub's sha256, and
      the sizes both list. Sources without either (Wago, Tukui) rely on TLS and the archive
      checks.
   3. Extract into `new/` with strict path checks.
   4. Only then swap.
   Any failure before the swap deletes the operation folder and leaves the addon untouched.
3. **Swap:**
   1. Write the journal atomically, listing the folders to move.
   2. For each affected folder, move the current `AddOns/X` to `old/X`, then `new/X` to
      `AddOns/X`. Affected folders are those of the addon's current group plus those in the
      release.
   3. On any error, undo the moves in reverse order.
   4. On success, delete the operation folder.
4. **Recovery at startup:** a leftover journal means a swap was interrupted. Every folder in
   `old/` is moved back, replacing any half-swapped folder, and the operation folder is deleted.
   Recovery always restores the previous version and never finishes a half-done install.
   *Extended in #216:* the journal and its folder are synced before the first move. An operation
   is deleted only when it has no journal and nothing in `old/`; a journal that can't be read or
   parsed, or a missing journal with saved folders, leaves it untouched and reported to the user.
   *Extended in #217:* a swap the app records writes a receipt after its last move and before
   the commit; it stays until the database record commits, and startup records leftover ones.
   Recovery deletes the receipt of a swap it undoes.
5. **Never overwrite another addon:** if a release folder already exists in `AddOns` but isn't
   one of the addon's current folders, the install is refused with an explanation. Folders are
   compared by identity on disk, not by name, because macOS volumes ignore case and Unicode
   normalisation.
   *Extended in #168:* the release must also **fit the addon**. It must contain the addon's main
   folder, or, when there is no main folder, share at least one folder with it. Otherwise it's
   probably a different addon (a wrong match), and the install is refused before anything moves.
   Folders a release adds are allowed (new modules). *Amended in #171:* folders a release no
   longer has stay out of the swap and go to the Trash afterwards; they're never deleted. If
   Addonium installed the current folders itself from the same source and project, that's the
   author's change and needs no question. If the addon is only matched, the update is refused
   until the user agrees: a folder vanishing on the first update after a match is suspect.
   Another source may package the addon differently (Questie from Wago ships `QuestieDB`,
   Questie from CurseForge doesn't).
6. **Archive checks:** absolute paths, `..` components and symlinks are refused. Entry count and
   total extracted bytes are capped, counting the bytes actually written. Every top-level folder
   must contain a TOC. One wrapper folder is unwrapped, and loose top-level files are ignored.
7. **Downloads use their own HTTP client**, so a source key never reaches a CDN after a redirect.
   The URL comes from the source right before the install and is never stored.
   *Amended in #158:* Wago's download links are on its own host and answer 401 without the key.
   That one source's key is sent with the download, to the source's own origin only. Redirects
   are followed one hop at a time, so the key is dropped as soon as a redirect leaves that origin.
   Every other source's downloads still carry no key.
8. **A record per installed addon** (`installed` table, schema 7): source, project, release ID,
   version, folders, the main TOC's `## Version` after the install, the time, and the previous
   release. It holds identifiers only (ADR-0010). Rollback re-downloads `previous_release_id`.
   While the TOC still shows the recorded version, the files count as that release for update
   checks. That gives exact results on sources without fingerprints (WoWInterface, GitHub,
   Tukui).

## Consequences
- No partial addon is ever loaded by the game: each folder is either the old one or the new one.
  Mixed folders exist only between two renames, and recovery repairs them.
- An install needs free disk space for the archive plus the extracted release. Nothing persists
  after success.
- `.addonium/` may briefly appear in `AddOns`; a leftover one is cleaned up at the next start.
- Folders that a release drops go to the Trash after the swap succeeded, never deleted; a failed
  swap never touches them. For a matched addon, only with the user's consent (#171).

## Alternatives considered
- **Staging in the app data folder:** often a different volume from the game, where moves become
  copies and lose atomicity.
- **Overwriting files in place:** a failure leaves a mix of versions, which breaks hard rule 7.
- **Keeping the previous zip for rollback:** rejected with the maintainer (#23); some addons are
  gigabytes.
