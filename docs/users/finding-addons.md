# Finding and installing addons

Addonium can find addons you don't have yet and install them, from the sites you turned on in
**Settings → Sources**.

<!-- screenshot: the Addons pane with "Find more" selected, showing search results -->

## Search

1. Open **Addons** and pick the game version at the top.
2. Click **Find more**, next to **Installed**.
3. Type the addon's name and press **Search**.

Addonium asks CurseForge, Wago, WoWInterface and Tukui at the same time, whichever of them you
turned on. GitHub and GitLab have no search, so they aren't asked.

When several sites have the same addon from the same author, it's shown once. The coloured
labels say which sites have it. Each result shows how often it was downloaded on that site, and
when it was last updated there. Download counts are each site's own, so they can't be compared
between sites.

If a site can't be reached, Addonium says so, and shows what the other sites found.

## Install

Click **Install**. Addonium downloads the newest stable release, checks it, and puts it in your
AddOns folder. It uses the first site in your order (Settings → Sources) that lets other apps
download the addon. If more than one site has it, a menu next to **Install** lets you pick
another.

An installed addon:

- **has its source confirmed**, so **Check for updates** keeps it up to date from that site;
- **can be rolled back** after its next update, like any addon Addonium installed.

Your addon settings aren't touched: a new addon has none yet.

## Things you may see

- **Installed · Show**: you already have this addon. Click it to open it in your list.
- **Its author doesn't let other apps download it**: on CurseForge, some authors only allow
  downloads on the site itself. Addonium respects that. If the same author publishes it on
  another site you turned on, Addonium offers it from there instead.
- **Also needs LibSomething, which isn't installed**: the addon needs another addon (often a
  library) to work. Search for it and install it too.
- **The release includes a folder that's already in your AddOns folder**: an addon with the same
  folders is already there, perhaps installed by hand or by another manager. Nothing was changed.
  Open **Installed** and use **Check for updates** to find where it comes from.

## What Addonium sends

A search sends what you typed, and the game version, to each site you turned on, with your own
keys. Logos are downloaded from the addresses those sites give, and are only kept until you quit
Addonium. See [Privacy](privacy.md).
