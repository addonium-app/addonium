# Your preferences

During setup, after choosing your sources, Addonium asks a few questions about how much it does
on its own. **Nothing automatic is switched on unless you tick it.** You can change every answer
later in Settings: update checks are under **General**, backups and the sync folder under
**Backups & sync**.

To open Settings, click **Settings** at the bottom of the sidebar, or choose
**Addonium → Settings…** in the menu bar. The shortcut is **⌘,** (Command and comma).

<!-- screenshot: the Preferences step of setup -->

## Addonium updates

**Check for new versions of Addonium automatically** (off until you turn it on). Once a day,
Addonium reads one small file from addonium.app to see if there's a new version. Nothing else is
sent. When there is one, you see what's new and choose **Install now** or **Later**. Addonium
never installs anything by itself.

The icon next to **Addonium** and its version, at the bottom right of the window, shows what
Addonium knows:

| Icon | Meaning |
|---|---|
| Dashed circle | Not checked yet. Hover to see when it last checked. |
| Check mark in a circle | Up to date. |
| Exclamation mark in a circle | The last check failed (for example, no internet). |
| Amber **Update to …** with a triangle | A new version is available. |

With automatic checks on, Addonium checks when it starts (at most once a day). It stays quiet
unless there's something new.

You can always check yourself: click **Addonium** and its version at the bottom right of the
window, or use **Settings → General → Software update**. While it checks you see a spinner. If
there's a
new version, the bottom bar shows **Update to …**. Click it to read what's new and choose
**Install now** or **Later**. While it installs, the bar shows how far along it is, and you can
keep using Addonium until it restarts.

### If Addonium says it can't start

If Addonium shows **Addonium couldn't start** and quits, the message says why. *Written by a newer
version of Addonium* means your settings were saved by a newer Addonium than the one you opened,
for example after you went back to an older copy. Download the latest version from
[addonium.app](https://addonium.app) and open that instead. Your settings and addons are kept.

<!-- screenshot: the "Addonium couldn't start" dialog -->

## Addon updates

**Check for addon updates when Addonium starts** (off until you turn it on). Each time you open
Addonium, it checks the game version it shows first, as the check button in the **Addons** pane
does. If you have more than one game version, tick the others you want checked too, under
**Game versions to check**. Updates found in a game version you're not looking at show as a
number on its button at the top of the **Addons** pane. Addonium only checks a game version once
you've confirmed where at least one of its addons comes from, so a fresh setup sends nothing by
itself. If a source can't be reached, there's no error message: the
addons show what's known, and you can check again by hand. Turned off, it only checks when you
ask. Either way, updates are installed only when you say so.

## Before launching

**Check for addon updates before launching** (off until you turn it on, in **Settings →
Launcher**). When you launch a game version, Addonium asks your sources about that game
version's addons. The game starts right away; anything new is shown to you, never installed by
itself. Launching from Addonium is coming in a later version; you can set this now, and it takes
effect then.

## Backups

**Back up addon settings before changing addons** (on unless you turn it off). Your addon
settings, such as your bars, your raid frames and your saved data, live in the game's `WTF`
folder. Before Addonium updates, rolls back or removes addons, it copies that folder, so you can
go back if something goes wrong. Choose how many backups to keep for each game version (3, 5,
10 or 20). Older ones are removed.

**Where backups go.** By default, in Addonium's own data folder:
`~/Library/Application Support/app.addonium.addonium/backups/`, one folder per game version.
Under the backups option you see the current location, with:

- **Change…** to keep them somewhere else (another drive, for example);
- **Show in Finder** to open the folder;
- **Use default** to go back to the default location.

Each backup holds only your addon *settings* (the `WTF` folder), usually a few megabytes. Addon
files aren't copied, so large addons such as voice packs don't fill your disk. Each backup is one
zip file named after when it was taken, in UTC (world time), for example
`WTF-2026-12-20T15-58-44Z.zip`. Addonium never changes your `WTF` folder when it backs it up,
only when you restore a backup.

### Restoring a backup

If an update has messed up your settings, you can put a backup back in **Settings → Backups &
sync**, under **Restore a backup**. Each game version's backups are listed, newest first, with
when they were taken and their size.

1. Quit World of Warcraft. The game saves your settings when it quits, so if it's still running
   it would overwrite the restored ones.
2. Choose **Restore…** next to the backup you want.
3. Addonium reminds you to quit the game. Choose **Restore**.

Before it restores anything, Addonium backs up the settings you have now, even if backups are
turned off. If you change your mind, restore that newer backup. If anything goes wrong during the
restore, your current settings stay exactly as they were.

<!-- screenshot: Settings, Backups & sync, the Restore a backup list with the quit-the-game reminder -->

If your `WTF` folder, or a folder inside it, is a link to a folder elsewhere (some players sync
their settings with Dropbox this way), Addonium won't restore over it, because the link would be
lost. Use the steps below instead.

Backups can't be kept inside a `WTF` folder: choose a folder somewhere else.

#### Restoring by hand

You can also restore a backup yourself in Finder:

1. Quit World of Warcraft.
2. Under the backups option, choose **Show in Finder**. Open the folder for your game version,
   for example `_retail_`.
3. Double-click the backup you want. macOS unzips it into a folder called `WTF`.
4. In your game version's folder (for example `World of Warcraft/_retail_`), rename the current
   `WTF` folder to `WTF-old`. Keep it until you're happy with the restored settings.
5. Move the unzipped `WTF` folder into your game version's folder, where the old one was.

<!-- screenshot: a backup folder in Finder with the zip files -->

## Addon details

**Show advanced addon information** (off unless you turn it on, in **Settings → General**). Shows
folder counts and how each addon's folders were grouped, in the Addons pane. Useful for
troubleshooting; most players don't need it.

## Sync folder

**Optional, not active yet.** Choose a folder that Dropbox, OneDrive, iCloud Drive or a similar
service keeps in sync. Once sync arrives, Addonium will keep a copy of your setup there: which
addons you use, where they come from, and your choices. Another computer can then set itself up
the same way. You can choose the folder now; nothing is written to it yet.

- It never contains your API keys or anything else secret.
- Each computer writes its own file, so two computers never overwrite each other.
- Choose **Stop syncing** to stop writing to the folder. The file already there stays, so other
  computers can still set themselves up from it.
- Choose **Remove sync file** to delete this computer's file from the folder. Addonium asks you to
  confirm first, and only ever removes this computer's own file, never other computers' files.

!!! note "In development"
    Checking before launching and the sync folder are still being built. Your choices are saved now, and each feature uses them as soon
    as it arrives.
