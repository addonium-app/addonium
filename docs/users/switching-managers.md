# Switching from another addon manager

If you used **WowUp**, **WowUp-CF** or **instawow** before, Addonium can use what it knows about
your addons: which site each one came from. That helps it recognise every addon exactly, including builds it
couldn't identify from the files alone (for example, Wago's builds of an addon that's also on
CurseForge).

## During setup

Setup has an **Import** step. Addonium doesn't look through your Mac on its own: the step waits
for you. Click **Where does Addonium look?** to see the exact places: WowUp's, WowUp-CF's and
instawow's folders in `~/Library/Application Support`.

- Click **Allow Addonium to look for other addon managers** to let it check those places, and
  only those.
- If it finds another manager's data, you see a summary of what it knows, for example *70 addons
  in 3 game versions · 55 from Wago · 22 from CurseForge*, and **Use these records to recognise
  my addons**, ticked unless you untick it.
- If it finds nothing, it says *No other addon managers found*. Just continue.
- Never used another manager? Click **Skip**. Addonium doesn't look, and doesn't use any records.

<!-- screenshot: the Import step of setup -->

## What Addonium reads, and what it doesn't

- It reads only the other manager's **list of your addons** (where each came from, its folders
  and version) and **which game installs** it knew about. For instawow, that's each profile's
  list and AddOns folder.
- It **never** reads the manager's other settings, which may hold your keys (instawow keeps its
  access tokens in its main settings file). The one exception is when you choose **Import keys
  from instawow** in the sources settings (see [Connecting your sources](sources.md)).
- It **changes nothing** in the other manager, and leaves your addon files and game settings as
  they are. You can keep using the other manager, or remove it, as you like.
- Records whose folders are no longer installed aren't used.
- Addons from Tukui (ElvUI, Tukui) are skipped for now: Addonium can't use Tukui yet.

Addonium still asks you to confirm each match before managing an addon, and updates go through
the usual update steps. If you'd rather the other manager keep looking after some addons, mark
them **Ignore this addon** (see [Your addons](your-addons.md)).
