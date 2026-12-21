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
(see below). Pinned addons are left out too (see below).

<!-- screenshot: the line above the list with "Update all 3" -->

## Update all game versions

If you play more than one game version, such as Retail and Classic, click **Update all game
versions** next to the game version buttons. Addonium then goes through each game version where
you confirmed where addons come from:

1. It checks for updates, as the check button does. The button says *Checking Classic…*.
2. It updates what it found, as **Update all** does: *Updating 3 addons in Classic…*. Your addon
   settings for that game version are backed up first.

When it's done, a message says how many addons were updated and where. Addons it left out, such as
pinned addons and addons whose files you changed, stay as they are. Anything that went wrong is
listed per game version.

<!-- screenshot: the "Update all game versions" button while it runs -->

## Beta and alpha releases

Addons follow stable releases. Some authors also publish test versions on CurseForge, Wago Addons
or GitHub. To get them:

1. Open the addon's row.
2. Under **Updates**, choose what to **Get**:
    - **Stable releases**: full releases only.
    - **Beta and stable**: betas too.
    - **Everything, alphas included**: every test version as well.

The row shows the newest release of your choice straight away. Test versions can have bugs. To go
back, choose **Stable releases**: the next stable release then replaces the test version, or roll
back now if you kept the previous version.

WoWInterface and Tukui publish one version of each addon, so there's nothing to choose there.

<!-- screenshot: an addon's details with the "Get" menu under Updates -->

## Pin an addon to its version

To keep an addon at the version you have, open its row and tick **Pin at 1.2.3** under
**Updates**. Its row then says **Pinned**. Addonium doesn't offer updates for it, and **Update all**
skips it. Untick the box to get updates again.

Pinning is per game version: pinning an addon in Retail doesn't pin it in Classic.

## Your addon settings are backed up first

Before it changes any addon, Addonium backs up your addon settings (the game's `WTF` folder), as
long as **Back up addon settings** is on in Settings. If the backup fails, nothing is updated.
See [Your preferences](preferences.md#backups) for where backups go.

## Files you changed yourself

If an addon's files don't match any release, perhaps because you edited them, its row says
**Modified locally**. For addons Addonium installed itself, it also notices when you change
their files afterwards, even on sites that can't compare files (WoWInterface, GitHub and
Tukui), and looks again just before it updates. Updating replaces your changed files with the
new release, so Addonium asks first:

- **Replace and update** installs the update.
- **Cancel** leaves the addon as it is.

Often Addonium can't tell which version changed files started from. Then the addon's details
show the latest release with **Replace with 11.2.4…** (with its version number) instead of an
update. It asks the same way, and **Replace** puts that release in place of your files.

Addons with changed files are always left out of **Update all** and **Update all game
versions**. Your addon settings (in `WTF`) aren't affected either way.

<!-- screenshot: an addon's details with "Modified locally" and "Replace with 11.2.4…" -->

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

## Roll back to the previous version

If an update causes trouble, you can go back to the version you had before, as long as Addonium
knows exactly which version that was.

1. Open the addon's row in the **Addons** pane.
2. Click **Roll back to 11.2.3** (with the earlier version number).
3. Click **Roll back** to confirm, or **Cancel**.

<!-- screenshot: an addon's details with the "Roll back to …" button and its confirmation -->

Addonium downloads the earlier version again from the same site and puts it in place of the
current one, just like an update: your addon settings are backed up first and stay as they are.
If you changed the addon's files yourself, the confirmation says that rolling back replaces them
too. When it's done, the row shows that an update is available again. The button then offers the
version you rolled back from, so you can go forward again the same way.

The button only appears when Addonium knows exactly which version you had, from the source the
addon still comes from, and when it can get that version back. Addonium knows the version when it
installed it itself, or, for an addon's first update, when the check found that your files were
exactly a release from that source (*Your files are exactly a release from this project*). After a
likely match, or when you changed the files yourself, there's nothing to roll back to.

- **CurseForge and GitHub** keep older releases, so Addonium downloads the earlier version again.
- **Wago, WoWInterface and Tukui** only offer the newest release. To roll back addons from them,
  turn on **Keep the previous version for rollback** for that source in **Settings → Sources**.
  Addonium then keeps a copy of the version each update replaces, and rolling back puts it back
  straight away, without downloading. The copy uses extra disk space, about as much again as those
  addons; the setting shows how much. Turning it off deletes the copies; your addons stay as they
  are.

If a site no longer offers the version, nothing is changed. Addonium says so, for example
*CurseForge no longer offers 2.3.0*, and greys out the button while Addonium stays open.

When a new release leaves out a folder and you keep previous versions, that folder is kept with
the previous version instead of going to the Trash, so rolling back brings it back.

## If an update fails

Nothing is changed: the version you had stays in place. A message says what went wrong, for
example that the site couldn't be reached. Try again later.

Addonium swaps an addon's folders only after the whole download has arrived and passed its
checks. If your Mac shuts down in the middle of an update, Addonium puts the previous version
back the next time it starts. Addons that were already updated stay updated, and Addonium
remembers their new version (for rolling back and checking for updates) the next time it starts.

In rare cases, for example when the disk was damaged, Addonium can't tell safely how to finish an
interrupted update. Then it changes nothing and shows a message listing the folders it left
alone. They may hold an addon's previous version. Your addons work as they are; if one is
missing, copy its folder from there into your AddOns folder. Delete the listed folders once you
no longer need them.

In rare cases, for example when the disk was damaged, Addonium can't tell safely how to finish an
interrupted update. Then it changes nothing and shows a message listing the folders it left
alone. They may hold an addon's previous version. Your addons work as they are; if one is
missing, copy its folder from there into your AddOns folder. Delete the listed folders once you
no longer need them.

Some updates can't be installed:

- **The author doesn't allow it.** Some authors only allow downloads on the site itself.
  Addonium respects that and doesn't offer the update there.
- **The download would replace another addon's folder.** Addonium refuses, so one addon never
  overwrites another.
- **The download isn't the addon you have.** If it doesn't contain the addon's main folder,
  Addonium suspects it matched the wrong project and changes nothing. Check where the addon comes
  from in its details, and choose another source if needed.

## Coming later

Rolling back to a version older than the previous one, and finding and installing new addons. Removing an addon is described in
[Your addons](your-addons.md#removing-an-addon).
