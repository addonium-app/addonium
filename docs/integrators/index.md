# For addon authors and integrators

This section explains how Addonium finds, matches and updates your addon, and which optional TOC
fields let you integrate more closely.

## How your addon gets matched

!!! info "In development"
    Matching addons to their sources is being built (milestone M2). Today Addonium finds your addon,
    reads its TOC and groups its folders; see the [TOC fields reference](toc-fields.md) for what
    already works.

Addonium will try the following in order and stop at the first confident result:

1. **Project IDs in your TOC:** `X-Curse-Project-ID`, `X-Wago-ID`, `X-WoWI-ID`.
2. **Fingerprints:** file hashes compared against the source's release index (CurseForge fingerprint API).
3. **Name search:** a fallback the user has to confirm.

The single most useful thing you can do: **put your project IDs in every TOC you ship.** The BigWigs
packager does this for you if configured.

### CurseForge fingerprints

CurseForge identifies each addon folder by a 32-bit fingerprint. Addonium computes it the same way
CurseForge does. The algorithm isn't officially documented, so ours was checked against
CurseForge's own fingerprints for real installed addons.

1. **Which files count:** the folder's own TOC files (`MyAddon.toc`, `MyAddon_Mainline.toc`, …) and
   `Bindings.xml`, then every file they load: the file lines in the TOCs, and the
   `<Script file="…"/>` and `<Include file="…"/>` references in XML files, followed through nested
   XML. Paths are case-insensitive. Files nothing references (READMEs, images, sounds, unused
   libraries) don't count.
2. **Each file** is hashed with MurmurHash2 (seed 1) after removing every space, tab, carriage
   return and line feed, so whitespace-only changes don't change the fingerprint.
3. **The folder fingerprint** is MurmurHash2 (seed 1) of the file hashes, sorted and written as
   decimal numbers one after another.

CurseForge reads XML references more narrowly than the game does. Addonium copies this, so you
don't need to change anything; it only explains why some loaded files don't count:

- `file = "x.lua"` (spaces around `=`) isn't counted, only `file="x.lua"`;
- references containing `..` (such as `file="..\Shared\x.xml"`) aren't counted.

## Multi-folder addons

Addons that ship several folders (a core plus modules, locale packs, voice packs) are shown as one
addon. Until Addonium matches your addon to its source (which tells it exactly which folders one
release contains), it groups folders from what's installed, conservatively and in this order:

1. **`## X-Part-Of: <Folder>`** (or `## Group: <Folder>`) naming a folder that's present.
2. **The same project ID** (`X-Curse-Project-ID`, `X-Wago-ID` or `X-WoWI-ID`) in several folders.
3. **A shared name prefix with an established group**, for example `MyMods-Party-*`.
4. **A required dependency with the same name stem**, for example `MyAddon_Mage` requiring
   `MyAddon`.
5. **A name extension** of a folder that's present, for example `MyAddon_deDE` next to `MyAddon`.

Folders that declare **different** IDs for the same source are never grouped together, even if
their names match. That's how a suite published as several projects stays several addons.
Folders that declare an ID are only grouped by rules 1 and 2.

**To make grouping reliable, put your project IDs and `## X-Part-Of: <YourMainFolder>` in every
folder's TOC.** The BigWigs packager can add the IDs for you.

## Distribution restrictions

If you have disabled third-party distribution on CurseForge, Addonium respects that and never
downloads your addon from CurseForge. Whether your addon may be distributed is your decision.

- If you also publish the addon on Wago Addons, WoWInterface or GitHub Releases, Addonium offers it
  from there instead, and tells the user why.
- If it isn't available anywhere else, users see a message pointing them to your project page.

To help Addonium find the alternative reliably, put every project ID you have (`X-Wago-ID`,
`X-WoWI-ID`, `X-Curse-Project-ID`) in your TOC, and keep the source link on your CurseForge
project up to date.

## Optional integration features

- [TOC fields reference](toc-fields.md), including the planned **user-triggered data upload** action.
