# Updating addons

Once you've confirmed where an addon comes from and checked for updates, Addonium can install
its update for you.

## Update one addon

1. In the **Addons** pane, click **Last checked for updates …** to check (see
   [Your addons](your-addons.md)). Addons with an update show a yellow triangle.
2. Open the addon's row.
3. Click **Update to 11.2.4** (with the new version number).

<!-- screenshot: an addon's details with the "Update to …" button -->

While it works, the row shows a spinner and *Downloading 40%*, then *Installing…*. When it's
done, a message says so, and the row shows the addon as up to date.

## Update all

When updates are available, an **Update all** button appears above the list, next to the check
button. It updates every addon with an update in this game version, a few at a time.

Addons whose files you changed yourself are left out of **Update all**. Update them one at a time
(see below).

<!-- screenshot: the line above the list with "Update all 3" -->

## Your addon settings are backed up first

Before it changes any addon, Addonium backs up your addon settings (the game's `WTF` folder), as
long as **Back up addon settings** is on in Settings. If the backup fails, nothing is updated.
See [Your preferences](preferences.md#backups) for where backups go.

## Files you changed yourself

If an addon's files don't match any release, perhaps because you edited them, its row says
**Modified locally**. Updating it replaces your changed files with the new release, so Addonium
asks first:

- **Replace and update** installs the update.
- **Cancel** leaves the addon as it is.

Your addon settings (in `WTF`) aren't affected either way.

## When a new release leaves out a folder

Sometimes a new release no longer includes one of the addon's folders. Addonium moves those
folders to the Trash, where Finder's **Put Back** can restore them, and tells you.

If Addonium installed the addon itself, that happens without asking: the author changed the
addon. If Addonium only recognised an addon you installed some other way, a missing folder can
mean the files came from a different site that packages the addon differently (Questie from
Wago includes `QuestieDB`, Questie from CurseForge doesn't). Then Addonium stops and asks in
the addon's details:

- **Update and move to Trash** installs the update and moves the folders it no longer needs to
  the Trash, where Finder's **Put Back** can restore them.
- **Cancel** leaves the addon as it is.

**Update all** skips such addons and tells you which ones need your answer.

## If an update fails

Nothing is changed: the version you had stays in place. A message says what went wrong, for
example that the site couldn't be reached. Try again later.

Addonium swaps an addon's folders only after the whole download has arrived and passed its
checks. If your Mac shuts down in the middle of an update, Addonium puts the previous version
back the next time it starts.

Some updates can't be installed:

- **The author doesn't allow it.** Some authors only allow downloads on the site itself.
  Addonium respects that and doesn't offer the update there.
- **The download would replace another addon's folder.** Addonium refuses, so one addon never
  overwrites another.
- **The download isn't the addon you have.** If it doesn't contain the addon's main folder,
  Addonium suspects it matched the wrong project and changes nothing. Check where the addon comes
  from in its details, and choose another source if needed.

## Coming later

Choosing beta or alpha releases, pinning an addon to its current version, rolling back to the
previous version, and finding and installing new addons. Removing an addon is described in
[Your addons](your-addons.md#removing-an-addon).
