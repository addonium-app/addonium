# Switching from WowUp

If you used **WowUp** or **WowUp-CF** before, Addonium can use what WowUp knows about your addons:
which site each one came from. That helps it recognise every addon exactly, including builds it
couldn't identify from the files alone (for example, Wago's builds of an addon that's also on
CurseForge).

## During setup

When Addonium finds WowUp's data on your Mac, setup shows an **Import** step:

- a summary of what WowUp knows, for example *70 addons in 3 game versions · 55 from Wago · 22
  from CurseForge*;
- **Use these records to recognise my addons**, ticked unless you untick it.

<!-- screenshot: the Import step of setup -->

## What Addonium reads, and what it doesn't

- It reads only WowUp's **list of your addons** (where each came from, its folders and version)
  and **which game installs** WowUp knew about.
- It **never** reads WowUp's other settings, which may hold your keys.
- It **changes nothing** in WowUp. You can keep using WowUp, or remove it, as you like.

Addonium still asks you to confirm each match before managing an addon. If you'd rather WowUp keep
looking after some addons, mark them **Ignore this addon** (see [Your addons](your-addons.md)).
