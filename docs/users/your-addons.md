# Your addons

The **Addons** pane lists the addons you already have, for each game version. It finds out
where each addon comes from, and you confirm it. Then it can update them: see
[Updating addons](updating.md).

## Choosing a game version

The buttons at the top switch between your game versions, in the same order as the Launcher.
In the Launcher, you can also click a game's addon count (for example *73 addons*) to jump
straight to its list.

## What's in the list

Many addons come as several folders, such as a core plus modules or language packs. Addonium
groups those into **one entry**, so the list shows addons the way you think of them, not
folders. The line at the top counts them, for example *18 addons (3 ignored)*. With **Show
advanced addon information** on (Settings → General), it also counts folders: *18 addons · 73
folders*.
On the right of that line, Addonium shows when it last checked this game version's addons for
updates, for example *Last checked for updates today at 14:05*. Click it to check now (see
[Checking your addons](#checking-your-addons)).

Each row starts with a **status icon**:

| Icon | Meaning |
|---|---|
| Green circle with a check | Up to date: you have the latest release (for confirmed addons, after a check) |
| Yellow triangle with an exclamation mark | An update is available (for confirmed addons, after a check) |
| Orange circle with an exclamation mark | Out of date: it's made for this game version, but for an older (or newer) patch. An update usually fixes that. |
| Grey circle with a slash | Not for this game version: it's made only for other game versions. Common in packs that ship modules for every game version, such as DBM's challenge modes on WoW Forever. Ignored by default. |
| Hollow grey circle | Not managed by Addonium yet: the addon is there, but Addonium didn't install it |

Then comes the addon's name. Once Addonium knows which project an addon is, it shows the
project's name, such as *DBM - Deadly Boss Mods*. The name the game shows is in the row's
details. Next come the addon's **version**, when it was **updated at its source** (the date of its latest
release, shown once you've confirmed where it comes from and checked), and when it was **updated
on your Mac**. The
label at the end shows **which site it comes from**: solid once you've confirmed it, dashed with
a question mark while it's only a suggestion.

Hover over an icon to see what it means.

Click a row to see the addon's author and description, and buttons to **open its page on each
site** Addonium knows it from: what the addon's files name, plus the sites a check finds. Links open
in your web browser. With **Show advanced addon information** on, you also see every folder it's
made of, with the reason each folder was grouped.

## Checking your addons

Click **Not checked for updates yet** (or **Last checked for updates …**) on the right, above
the list. Addonium then asks each source you turned on which project every addon belongs to.
Checking covers only the game version you're looking at. Rows fill in as their answers arrive;
a spinner marks the ones still being checked, and confirming waits until the check is done.
It also looks up the latest release of each addon. Once an addon's source is confirmed, the line
above the list counts the updates available, for example *3 updates available*.
While it works, the text reads *Checking for updates…* and the arrow turns into a spinner. When
it's done, a message sums up what it found, for example *Checked 45 addons: 3 updates available,
2 ready to confirm, 1 not found*.

### Latest release and updates

Open a confirmed addon's row to see its **latest release** and its date, for example *Up to date
with the latest release, 11.2.3 (12 Dec 2026).* Addonium knows you have it when your files are exactly
that release. When it can't tell that from the files, it compares version numbers.

- Addons follow **stable** releases unless you choose otherwise. See
  [Beta and alpha releases](updating.md#beta-and-alpha-releases).
- If an addon's files were changed locally, Addonium can't tell whether you have the latest
  release, and says so.
- To install an update, open the row and click **Update to …**, or use **Update all** above the
  list. See [Updating addons](updating.md).

Addonium checks when you click, or once when it starts if you turned that on (see
[Your preferences](preferences.md#addon-updates)). It skips ignored addons, and it talks to each site directly
with your own key: nothing goes through anyone else.

<!-- screenshot: the check button while checking -->

### Confirming where an addon comes from

Addonium only manages an addon once you've confirmed where it comes from. After a check, a
banner above the list says how many addons are waiting. When only a few are, it names them:
click a name to open that addon. Open a row to see **Where it comes
from**: what Addonium found on the left, and the controls on the right.

<!-- screenshot: the confirm banner above the addon list, and an open row's "Where it comes from" panel -->


- The menu lists every site the addon was found on. The suggested one is picked for you: the
  first site in your order (Settings → Sources) that **can deliver it**. Some authors don't let
  other apps download their addon from a site. Addonium respects that, picks the next site in
  your order, and tells you why.
- A site that's turned off, or that still needs its key, is never suggested, even when your
  other addon managers used it. It's still in the menu, marked *turned off* or *needs a key*.
  Turn it on in Settings → Sources if you'd rather get the addon from there.
- A site whose project has **no stable release for this game version** isn't suggested either,
  because it couldn't update the addon. Addonium suggests the next site that has one and says
  why, or, if none does, suggests nothing and leaves the addon out of **Confirm all**. You can
  still pick a site yourself and follow its beta releases.
- If an addon's own files say which site it comes from, and that site is turned off or still
  needs its key, the addon's details say so, for example *Its files say it comes from Tukui,
  which is turned off*. Turn the site on (or add its key) in Settings → Sources and check
  again. Addonium learns this from the addon's files alone: it asks nothing of a site you
  turned off.
- Sometimes your other addon managers name **different projects** for one addon on the same
  site, for example an old GitHub repository and its fork. Addonium then lists them all, each
  with its project ID (on GitHub, the repository), and suggests none of them. Pick the right one
  yourself.
- Next to the menu, Addonium says how sure it is. *Your files are exactly a release from this
  project* is the surest. *A likely match* means you should check it's the right addon.
- Click **Confirm**. From then on, a check asks only that site about the addon, which is
  faster, and the menu shows only that site. **Forget** removes the confirmation. To switch to
  another site, click **Forget**, check again, and confirm the other site. If the confirmed
  site doesn't allow other apps to download the addon, the menu still lists the other sites
  that have it.

If many addons are sure matches, click **Confirm all** in the banner instead. It confirms only
the sure ones; the banner names the likely ones (or counts them, if there are many), which you
check yourself, one by one. Click a name to open that addon. Their source label in the list is
dashed. Addons with different projects to pick from are always left
for you to look at.

If none of your sources has an addon, the row says so. Searching for it by hand comes in a
later update.

### Modified locally

If an addon's files don't match any release on your sources, its row shows **Modified locally**.
Either the files were edited, or they come from somewhere else. Addonium will never replace them
without asking you first.

### Missing dependency

Some addons need another addon, often a library, to work. If one of those isn't installed for
this game version, the row shows **Missing dependency**. Open the row to see which one, for
example *Requires LibDataBroker, which isn't installed.* The game usually won't load the addon
until it's there.

For now, install the missing addon yourself (from its site, or through Addonium once it's in
your list). Installing missing libraries for you comes in a later update. Ignored addons show the
warning in their details too, but not in the row. Addonium only reads this from the addon's own
files; it doesn't ask anyone.

## Ignoring an addon

If another program looks after an addon, or you simply want Addonium to leave it alone, open its
row and tick **Ignore this addon**. Addonium then won't check, update or change it. It stays in
the list, dimmed, with an **Ignored** label. Untick it to let Addonium manage it again.

Addons that aren't made for this game version are ignored automatically. You can still untick
the box if you want Addonium to look after one anyway. Your choice is remembered separately for
each game version.

<!-- screenshot: Addons pane with grouped addons -->

## Removing an addon

Open the addon's row and click **Remove…**. Addonium asks first:

- **Move to Trash** moves the addon's folders to the Trash. Changed your mind? Open the Trash in
  Finder, select the folders and choose **Put Back**.
- **Cancel** leaves it as it is.

Your addon settings (in `WTF`) stay as they are. If **Back up addon settings** is on, Addonium
backs them up first, as it does before updates. Addonium also forgets where the addon came from.

<!-- screenshot: the Remove confirmation in an addon's details -->

## Searching

Type in **Search** to filter by name: both the project's name and the name the game shows count.
Folder names count too, so searching for `DBM-Party` finds the addon that contains those folders.

This only searches the addons you have. To find new ones, use **Find more**: see
[Finding and installing addons](finding-addons.md).

## Is it safe?

Yes. Reading your addons only **reads** files; nothing is changed. Checking sends each source
only what it needs to recognise your addons: fingerprints of the files (numbers computed from
them, not the files themselves), project IDs from the addons, and their names for searching.
