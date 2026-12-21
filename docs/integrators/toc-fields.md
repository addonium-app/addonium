# TOC fields reference

## Checklist for addon authors

1. **Put your project IDs in every folder's TOC:** `X-Curse-Project-ID`, `X-Wago-ID`, `X-WoWI-ID`.
   They're the most reliable way to match and group your addon. The BigWigs packager can add them.
2. **For multi-folder addons, add `## X-Part-Of: <YourMainFolder>` to every secondary folder.**
3. **Name every TOC after its folder**, plus a game-version suffix where needed (`MyAddon_Vanilla.toc`);
   see [which TOC is used](#which-toc-is-used-for-each-game-version).
4. **List every interface you support** in `## Interface`, separated by commas.
5. If you use `## AllowLoadGameType`, use the values the game knows (see below).

## Fields Addonium reads

| Field | What Addonium does with it |
|---|---|
| `## Title`, `## Title-<locale>` | Display name (escape codes stripped; localised when available) |
| `## Notes`, `## Notes-<locale>` | Description in the addon's details |
| `## Version`, `## Author` | Shown in the list and details |
| `## Interface` | Compatibility with each game version ("Out of date" when it isn't listed) |
| `## AllowLoadGameType` | "Not for this game version" when it excludes the game |
| `## X-Curse-Project-ID`, `## X-Wago-ID`, `## X-WoWI-ID`, `## X-Tukui-ProjectID` | Grouping, and matching to that source |
| `## X-Part-Of`, `## Group` | Grouping: names the addon a folder belongs to |
| `## Dependencies`, `## RequiredDeps` | Grouping (with a shared name stem); a "missing dependency" warning when one isn't installed |
| `## OptionalDeps` | Read; never warned about |
| `## SavedVariables`, `## SavedVariablesPerCharacter` | Read; used by the planned upload action |
| `## LoadOnDemand` | Read |

Other fields are kept as-is but not used.

## How Addonium reads your TOC

- **As data, never as code.** Only `## Key: Value` lines and the file list are read.
- **Encodings:** UTF-8 (with or without BOM), UTF-16 with a BOM, and, for very old files,
  Windows-1252. LF and CRLF line endings both work.
- **Escape codes are stripped for display.** Colours (`|cAARRGGBB…|r`), textures (`|T…|t`) and
  atlas icons (`|A…|a`) are removed from `Title` and `Notes`, and `||` becomes `|`.
- **Localised fields:** `Title-deDE`, `Notes-frFR` and so on are used for that locale, falling
  back to the plain field.
- **If a field appears twice, the first one counts.** Keys are case-insensitive. Lines with
  load conditions are the exception (next point).
- **Per-line load conditions:** a line may end in `[AllowLoadGameType …]` and/or
  `[ExcludeLoadGameType …]`, and the same field may then appear once per game version:

    ```toc
    ## Title: MyAddon Mists [AllowLoadGameType mists]
    ## Title: MyAddon [AllowLoadGameType standard]
    ## Title: MyAddon Forever [AllowLoadGameType camelot][ExcludeLoadGameType standard, classic]
    ```

    For each game version, the first line that applies counts; a line without conditions applies
    to every game version. The conditions are never shown. This works for every field, including
    `## Dependencies` and `## OptionalDeps`. If no line applies, the field counts as absent for
    that game version. The values are the same as for `## AllowLoadGameType` (below), plus
    `camelot` for WoW Forever (observed on lines only).
- **`## Interface`** may list several versions separated by commas. Entries that aren't numbers
  are ignored.
- **Dependencies:** `## Dependencies` and `## RequiredDeps` are merged; `## OptionalDeps` is read
  separately. An addon's required dependencies are those of all its folders, minus its own
  folders. One counts as installed if a folder of that name (case-insensitive) is in the same
  game version's `AddOns`, even if it belongs to another addon or the game wouldn't load it.
  Otherwise the addon is flagged *Missing dependency*. Blizzard's own `Blizzard_*` addons are
  never reported missing. List only what your addon can't load without: anything it merely
  works better with belongs in `## OptionalDeps`.
- **Project IDs:** a malformed `X-Curse-Project-ID`, `X-WoWI-ID` or `X-Tukui-ProjectID` (not a number) is ignored, so
  check yours.
- **Grouping and loading hints:** `## X-Part-Of` (or `## Group`) names the addon a folder belongs
  to, and `## AllowLoadGameType` is read as a list.
- **Large TOCs are fine.** Some addons generate TOCs of tens of megabytes as a data store; files up
  to 256 MB are read.

## Which TOC is used for each game version

Like the game, Addonium looks for a TOC named after your folder with a game-version suffix,
then falls back to the plain one. Both `_` and `-` work before the suffix, and matching is
case-insensitive. TOCs whose name doesn't match the folder are ignored, as the game does.

The game version is identified by its **version number** (for example 1.15.9 → interface `11509`),
not by the folder or product name.

| Game version (interface) | Suffixes tried, in order | Evidence |
|---|---|---|
| Classic Era (115xx) | `_Vanilla`, `_Classic` | observed |
| WoW Forever (160xx) | `_Forever`, `_Camelot` | observed (both declare 160xx) |
| Burning Crusade (2xxxx) | `_TBC`, `_BCC`, `_Classic` | `_TBC` observed |
| Wrath / Titan (3xxxx) | `_Wrath`, `_WOTLKC`, `_Classic` | `_Wrath` observed |
| Cataclysm (4xxxx) | `_Cata`, `_Classic` | observed |
| Mists of Pandaria (5xxxx) | `_Mists`, `_Classic` | observed |
| Retail (100000+) | `_Mainline` | widely used; not yet observed by us |

"Observed" means seen on a real install, with TOCs of that suffix declaring that interface. If
your addon uses a suffix the game loads but Addonium doesn't list, please
[open an integrator request](https://github.com/addonium-app/addonium/issues/new/choose).

- **Compatibility:** if the chosen TOC's `## Interface` lists the game's interface number, the
  addon is current. If it lists others, the game treats it as out of date. That's normal for
  packages that ship modules for several game versions.
- **`## AllowLoadGameType`:** respected when present. Values seen in the wild are `standard`
  (Retail), `vanilla`, `tbc`, `wrath`, `titan`, `cata`, `mists` and `classic` (any Classic
  version). For game versions whose type isn't known yet (WoW Forever), it isn't evaluated.

## Planned: user-triggered upload action (post-v1, draft)

!!! warning "Draft specification"
    Not implemented yet. The field names may change before release. Feedback welcome.

Some addons collect data that their authors want back (loot tables, drop rates, crash diagnostics).
Today that means asking users to dig a file out of `WTF/` and paste it into Discord. This action
replaces that with one button, always under the user's control.

### Fields

```toc
## X-Submit-Endpoint: https://example.com/api/submit
## X-Submit-File: MyAddonDB
## X-Submit-Info: https://example.com/what-we-collect
```

| Field | Required | Meaning |
|---|---|---|
| `X-Submit-Endpoint` | yes | HTTPS URL the payload is `POST`ed to. Plain HTTP is rejected. |
| `X-Submit-File` | yes | Name of **one** SavedVariables table already declared in this TOC's `## SavedVariables` or `## SavedVariablesPerCharacter`. Anything else is rejected. |
| `X-Submit-Info` | yes | Human-readable page explaining what you collect and why. Shown in the consent dialog. |

### What Addonium does

1. The user clicks **Submit data** on your addon's row. Nothing is ever sent automatically.
2. A consent dialog shows the endpoint host, your info page, the payload size, when the data was last saved by the game, and which accounts/characters are included. The user can preview the exact JSON.
3. The SavedVariables file is **parsed as data** (never executed), the named table is converted to JSON, gzipped and posted.
4. Account folder names (Battle.net identifiers) are replaced with stable anonymous indices.
5. Upload is blocked while the game is running, because SavedVariables are only written on logout or `/reload`.

### Trust and re-consent

The user can mark your addon as trusted to skip the dialog. Trust is bound to **addon + endpoint host +
declared file**. If an update changes any of them, trust resets and the dialog returns.

### Request format

```http
POST /api/submit HTTP/1.1
Content-Type: application/json
Content-Encoding: gzip
X-Client: Addonium/<version>
X-Addon: <addon folder name>/<addon version>
X-Game-Flavor: retail | classic | classic_era | …
```

Body: `{ "schema": 1, "addon": "...", "version": "...", "flavor": "...", "data": { ... } }`

Your endpoint may respond `200` with `{ "receipt_url": "https://..." }`; Addonium shows it to the user
as "View your submission". No redirects to other hosts are followed.
