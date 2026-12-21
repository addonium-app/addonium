# Finding your World of Warcraft installation

Addonium finds World of Warcraft by itself. You don't need to point it anywhere.

## Where it looks

Addonium looks in the folder Battle.net uses by default:

```
/Applications/World of Warcraft
```

If you installed the game somewhere else, for example on another drive, add it yourself. During
setup, the **Your games** step has an **Add another install…** button. Choose the World of
Warcraft folder: the one that holds `_retail_`, `_classic_` and so on. Choosing one of those
folders, or the game app itself, works too. Addonium only reads it, and you can remove it again
from the same place. Nothing on disk changes.

### Two installs with the same game version

Addonium can't yet manage two installs that have the same game version, for example two copies of
*Retail* on different drives. This is planned
([#224](https://github.com/addonium-app/addonium/issues/224)).

- If you add an install whose game version Addonium already manages from another install, it isn't
  added. The message says which game version and where Addonium already finds it. To use the new
  copy instead, remove the other install first.
- A leftover folder (the game isn't installed there any more) never blocks you. If you moved the
  game to another drive, add the new folder and Addonium uses it.
- If two installs with the same game version are found anyway, Addonium uses the first one. The
  other one is listed in **Your games** as *Ignored*, and nothing Addonium does touches it.

<!-- screenshot: Your games step with an ignored game version -->

## What you'll see

Open the **Launcher** pane. Each game version you have installed, for example *Classic Era* or
*Forever*, gets a large icon with its name and the number of addons it has. The icons come from the
game itself. Click the addon count to see that game version's addons (see
[Your addons](your-addons.md)).

- A game version that Battle.net isn't currently managing is shown **greyed out**.
- Game versions that aren't installed any more don't appear, even if their addons folder is still
  on your Mac.

<!-- screenshot: Launcher pane with game icons -->

## Changing the order

Go to **Settings → Launcher** and use the arrow buttons to move a game up or down. The
Launcher follows the new order straight away, and Addonium remembers it.

## Is it safe?

Yes. Finding your game and its icon only **reads** files. Addonium never changes game files, and it doesn't
connect to the internet to do this.
