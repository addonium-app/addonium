# For addon authors and integrators

This section explains how Addonium finds, matches and updates your addon, and which optional TOC
fields let you integrate more closely.

## How your addon gets matched

For each addon in each game version, Addonium gathers evidence from every source the user enabled.
Each candidate project gets a confidence:

| Evidence | Confidence |
|---|---|
| CurseForge fingerprints or Wago hashes: every installed folder is exactly in one release | **Certain** |
| CurseForge fingerprints or Wago hashes: the main folder is exactly in a release | High |
| A project ID in your TOC (`X-Curse-Project-ID`, `X-WoWI-ID`, `X-Tukui-ProjectID`) | High |
| WoWInterface or Tukui lists a file with exactly your folders, and only one project does | High |
| Another addon manager (WowUp, instawow, the Wago App, the CurseForge app, CurseBreaker, LemonUp) recorded this project for the addon | High |
| Several projects contain your main folder | Medium |
| Evidence that would be High names two or more projects on one source (for example two managers' records naming different GitHub repositories), and no Certain match settles it | Medium, each |
| A name search finds a project with exactly your addon's title | Medium |
| Other name search results | Low |
| Another manager's record lists your folder inside a differently named addon | Low |

The search uses your addon's title without version numbers (`QuestieDB v1.1.10` searches for
`QuestieDB`). A result counts as an exact name when it equals that title or the folder name.
A name search only runs when nothing reached High, or when every High result is withheld from
third-party clients (see below). Conflicting projects on one source are all offered, and the user
picks one; none of them is suggested or confirmed in bulk. Users confirm matches; Addonium never
acts on a guess. Once a
user confirms a project, Addonium stops matching the addon and asks only that project for
updates.

If your TOC names a CurseForge project but no release of it has the installed files, Addonium marks
the addon **modified locally**. It never overwrites such an addon without asking. This also happens
when someone installed a build CurseForge doesn't host, for example from GitHub.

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

### Wago Addons hashes

Wago identifies folders by a hash of the **same files**, computed differently: MD5 of each file's
raw bytes (whitespace counts), the hex digests sorted and joined, then MD5 of that text. Wago and
CurseForge build their release zips separately, so the same version can differ between them.
Addonium checks each source with its own hash, so either source can recognise your files.

## Multi-folder addons

Addons that ship several folders (a core plus modules, locale packs, voice packs) are shown as one
addon. Until Addonium matches your addon to its source (which tells it exactly which folders one
release contains), it groups folders from what's installed, conservatively and in this order:

1. **`## X-Part-Of: <Folder>`** (or `## Group: <Folder>`) naming a folder that's present.
2. **The same project ID** (`X-Curse-Project-ID`, `X-Wago-ID`, `X-WoWI-ID` or `X-Tukui-ProjectID`) in several folders.
3. **A shared name prefix with an established group**, for example `MyMods-Party-*`.
4. **A required dependency with the same name stem**, for example `MyAddon_Mage` requiring
   `MyAddon`.
5. **A name extension** of a folder that's present, for example `MyAddon_deDE` next to `MyAddon`.

Folders that declare **different** IDs for the same source are never grouped together, even if
their names match. That's how a suite published as several projects stays several addons.
Folders that declare an ID are only grouped by rules 1 and 2.

**Once a release matches exactly** (by file fingerprints), its file list settles it. Every
other addon whose folders are all in that release, **with the same files** (the same CurseForge fingerprint or Wago hash), joins it,
unless it declares another project for that source. A release's folder names alone never
group anything. The main folder is the one that declares the matched project ID. Addonium
remembers this, and also groups the folders of a release it installed itself. Folders named
only in `## OptionalDeps`, without IDs or `## X-Part-Of`, are grouped this way: until the first
check, they show as separate addons.

**To make grouping reliable, put your project IDs and `## X-Part-Of: <YourMainFolder>` in every
folder's TOC.** The BigWigs packager can add the IDs for you.

## Distribution restrictions

If you have disabled third-party distribution on CurseForge, Addonium respects that and never
downloads your addon from CurseForge. Whether your addon may be distributed is your decision.

- If you also publish the addon on Wago Addons, WoWInterface, GitHub Releases or GitLab Releases, Addonium offers it
  from there instead, and tells the user why.
- If it isn't available anywhere else, users see a message pointing them to your project page.

To help Addonium find the alternative reliably, put every project ID you have (`X-Wago-ID`,
`X-WoWI-ID`, `X-Curse-Project-ID`) in your TOC, and keep the source link on your CurseForge
project up to date.

## Publishing on GitHub

Addonium installs addons from **files uploaded to a GitHub release**. It never uses the source
archives GitHub generates for every tag, because they lack the libraries your packager adds and
still contain `@project-version@`. A repository with tags but no release files has nothing
Addonium can install.

- **Best: use the [BigWigs packager](https://github.com/BigWigsMods/packager)** and let it upload
  `release.json`. Addonium reads it to pick the right file for each game version.
- **Otherwise, name files by game version:** `MyAddon-1.2.zip` for Retail and
  `MyAddon-1.2-classic.zip`, `-bcc`, `-wrath`, `-cata` or `-mists` for the others. A release with a
  single unmarked zip is offered for every game version. `-nolib` files are ignored.
- **Channels:** mark test builds as a GitHub prerelease, or put `beta` or `alpha` in the tag
  (`v1.2.0-beta1`).
- **Link your repository** from your CurseForge project's source link. Addonium uses it to offer
  your GitHub releases when CurseForge can't deliver the addon.

## Publishing on GitLab

GitLab works like GitHub, on gitlab.com only. Addonium installs files **linked from a GitLab
release** and never the generated source archives.

- **The file must be on gitlab.com**, for example uploaded to the project's package registry or
  as a project upload, over https. Addonium doesn't download release links to other websites, so
  users' downloads stay with the source they turned on. When the file for a game version is
  elsewhere, that release isn't offered for it.
- **File names and `release.json`** work as on GitHub (see above). Screenshot links
  (`image`) and runbooks are ignored.
- **Channels:** GitLab has no prerelease flag, so put `beta` or `alpha` in the tag or the
  release's name. Releases dated in the future (upcoming releases) aren't offered until then.
- **Projects in subgroups** (`group/subgroup/project`) are fine.

## Optional integration features

- [TOC fields reference](toc-fields.md), including the planned **user-triggered data upload** action.
