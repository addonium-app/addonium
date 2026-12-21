# ADR-0015: Write to `WTF` only on an explicit user action

- **Status:** Accepted
- **Date:** 2026-12-21

## Context
Hard rule 2 said Addonium writes only inside `Interface/AddOns` and its own backup locations.
Restoring a `WTF` backup from Settings (#195) has to replace the game version's `WTF` folder, and
cleaning up settings that removed addons left behind will have to delete files in it. Both are
things the player asks for, and doing them by hand in Finder is harder and less safe.

## Decision
Addonium may write to a game version's `WTF` folder, and to a staging folder next to it, only
when the player explicitly asks for that change in the app, such as restoring one of
Addonium's own `WTF` backups. Every such change:

- backs up the current `WTF` first, even when automatic backups are off;
- is atomic: it's staged next to `WTF` on the same disk and swapped in by rename, and it
  recovers from an interruption at the next start;
- never runs in the background, or as a side effect of another action such as an update.

Everything else in hard rule 2 stands: no changes to Blizzard game files (CASC data,
`.build.info`, executables), and no other writes inside the game folder.

## Consequences
- Restoring a backup works in the app (#195), and later cleanups can follow the same pattern.
- The game writes `WTF` when it quits, so a restore while it runs can be undone by the game.
  Until Addonium detects a running game (#200), the confirmation asks the player to quit first.
- A `WTF` that is a link to a folder elsewhere isn't replaced; the player restores it by hand.

## Alternatives considered
- **Keep the rule and only document manual restore steps.** Rejected: unpacking a zip over `WTF`
  by hand is error-prone, and leaves no backup of what it replaced.
- **Restore into `WTF` file by file.** Rejected: an interruption would leave a mix of old and
  restored files.
