# Switching from another addon manager

If you used **WowUp**, **WowUp-CF**, **instawow**, the **Wago App**, the **CurseForge app**, **CurseBreaker** or **LemonUp** before, Addonium can use what it knows about
your addons: which site each one came from. That helps it recognise every addon exactly, including builds it
couldn't identify from the files alone (for example, Wago's builds of an addon that's also on
CurseForge).

## During setup

Setup has an **Import** step. Addonium doesn't look through your Mac on its own: the step waits
for you. Click **Where does Addonium look?** to see the exact places: WowUp's, WowUp-CF's,
instawow's, the Wago App's, the CurseForge app's and LemonUp's folders in `~/Library/Application Support`,
for the Wago App, the small `.wago` files it leaves in your addon folders, and, for CurseBreaker,
the `CurseBreaker.json` file in each game version's `WTF` folder (such as `_retail_/WTF`).

- Click **Allow Addonium to look for other addon managers** to let it check those places, and
  only those.
- If it finds another manager's data, you see a summary of what it knows, for example *70 addons
  in 3 game versions · 55 from Wago · 22 from CurseForge*, and **Use these records to recognise
  my addons**, ticked unless you untick it.
- If it finds a manager but can't read its data, it says *Couldn't read* and the manager's name,
  with the reason and what you can do. For example, if instawow's database is a newer version
  than Addonium understands, update Addonium. Until then, confirm where each of those addons
  comes from yourself in the **Addons** pane (see [Your addons](your-addons.md)).
- If it finds nothing, it says *No other addon managers found*. Just continue.
- Never used another manager? Click **Skip**. Addonium doesn't look, and doesn't use any records.

<!-- screenshot: the Import step of setup -->

## What Addonium reads, and what it doesn't

- It reads only the other manager's **list of your addons** (where each came from, its folders
  and version) and **which game installs** it knew about. For instawow, that's each profile's
  list and AddOns folder. For the Wago App, it's where your game is and the `.wago` file in each
  addon folder it installed. For the CurseForge app, it's its list of game installs and their
  addons. Addons the CurseForge app only guessed at aren't used. For CurseBreaker, it's the list
  of addons in its file. That file also holds your Wago and GitHub keys: Addonium skips them and
  never keeps them. For LemonUp, it's each profile's list of addons and the AddOns folder that
  list belongs to. LemonUp's settings files, which hold your keys, are never opened.
- The CurseForge app only knows the game versions it found itself. If it missed one, Addonium
  has no CurseForge app records for that version, and recognises those addons the usual way.
- It **never** reads the manager's other settings, which may hold your keys (instawow keeps its
  access tokens in its main settings file). The one exception is when you choose **Import keys
  from instawow** in the sources settings (see [Connecting your sources](sources.md)).
- It **changes nothing** in the other manager, and leaves your addon files and game settings as
  they are. You can keep using the other manager, or remove it, as you like.
- Records whose folders are no longer installed aren't used.
- Addons from Tukui (ElvUI, Tukui) are recognised too, from WowUp, instawow, CurseBreaker and
  LemonUp records.
- CurseBreaker and LemonUp name some addons by their web address on Wago rather than by number. Addonium
  asks Wago which addon that is when you check for updates, using your own Wago key. Without a
  Wago key, Addonium recognises those addons the usual way.
- CurseBreaker's development versions (names ending in `:dev`) and addons it still lists from
  sites it no longer supports, such as CurseForge, aren't used.
- LemonUp addons you installed by hand (not from a site) aren't used. Nor is a LemonUp profile
  that doesn't say which AddOns folder it manages: open LemonUp once with that profile, and it
  records the folder.

## When a check can't read another manager

If you chose to use another manager's records, every addon check reads them again. If they can't
be read any more, for example after the other manager updated and changed how it stores them, the
check still runs, and a message says which manager it is, why, and what to do. Addons that only
that manager's records could identify then need you to confirm where they come from.

Addonium still asks you to confirm each match before managing an addon, and updates go through
the usual update steps. If you'd rather the other manager keep looking after some addons, mark
them **Ignore this addon** (see [Your addons](your-addons.md)).
