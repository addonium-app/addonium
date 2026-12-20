# ADR-0014: Keep the previous version for rollback, per source

- **Status:** Accepted
- **Date:** 2026-12-21

## Context
ADR-0013 rolls back by downloading the previous release again: nothing large is kept locally
(spec §6.2, #23), because some addons are hundreds of megabytes. That works on sources that list
a project's older releases, CurseForge and GitHub. Wago lists only the newest release per channel,
and WoWInterface and Tukui only the current one. There the previous release is almost always gone
from the source, so rolling back can't work, and offering the button only to fail misleads.

Rolling back on those sources needs a local copy. Whether that disk space is worth it is the
user's choice.

## Decision
1. **A per-source setting, off by default:** *Keep the previous version for rollback*. Only
   sources that don't list older releases offer it (`setup::lists_older_releases`: Wago,
   WoWInterface, Tukui). It's stored as the setting `sources.keepPrevious`, a JSON list of sources.
   The setting says it uses extra disk space and shows how much the kept copies use.
2. **What is kept:** when it's on, an update of an addon Addonium installed itself (its install
   record names the current release and lists every current folder) keeps the replaced version.
   That's the whole of `old/` from the swap, so folders the new release drops are kept with it
   instead of going to the Trash.
3. **Where:** `Interface/AddOns/.addonium-previous/<addon>/`, with `folders/` and `kept.json` (the
   release's source, project, release ID and version). It's beside the staging folder, on the same
   volume, so keeping and restoring are renames with no copying. It's a dot folder, so WoW and the
   scanner skip it, and it stays inside `Interface/AddOns` (hard rule 2). One kept copy per addon:
   a newer one replaces it.
4. **Crash safety:** after a successful swap, the operation is committed (its journal deleted)
   before `old/` is moved away, so `recover` never undoes a finished swap with half of the old
   version. A kept copy is built in a temporary dot folder and renamed into place, so it's either
   complete or absent. If keeping fails, the update still stands: dropped folders go to the Trash
   as before.
5. **Rollback** uses a kept copy whose `kept.json` matches the record's previous release, without
   downloading. The version it replaces is kept in turn, so rolling back again goes forward. With
   no such copy it downloads, as ADR-0013 says. **Roll back** is offered only where it can work:
   the source lists older releases, or a matching kept copy exists.
6. **Removal:** turning the setting off deletes that source's kept copies in every game version.
   They're Addonium's own copies, and the installed addons aren't touched. Removing an addon
   deletes its kept copy.

This supersedes ADR-0013's "nothing large is kept locally" for these sources, when the user
chooses it. ADR-0013 stands otherwise.

## Consequences
- Rolling back works on Wago, WoWInterface and Tukui for users who want it, instantly and offline.
- Disk use roughly doubles for those addons while it's on. The setting says so and shows the size.
- Kept copies live in the game's `AddOns` folder, so they count toward that folder's size and are
  removed if the user deletes the game. Moving them elsewhere would need a copy whenever the
  volumes differ.
- Only one step back. Older versions still need the source to list them.

## Alternatives considered
- **Keep zips in Addonium's data folder:** a copy on every update (and possibly across volumes), plus
  an unzip to restore. Renames within `AddOns` cost nothing.
- **Keep for every source:** wasted space on CurseForge and GitHub, where downloading again works.
- **No setting, always keep:** some addons are very large. The user decides.
