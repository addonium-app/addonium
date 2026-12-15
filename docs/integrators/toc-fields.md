# TOC fields reference

## Fields Addonium reads today (planned for v1)

| Field | Purpose |
|---|---|
| `## Title`, `## Version`, `## Author`, `## Interface` | Display and compatibility |
| `## X-Curse-Project-ID` | CurseForge project match |
| `## X-Wago-ID` | Wago Addons project match |
| `## X-WoWI-ID` | WoWInterface project match |
| `## Dependencies`, `## RequiredDeps`, `## OptionalDeps` | Dependency warnings |
| `## SavedVariables`, `## SavedVariablesPerCharacter` | Files the addon owns (used by the upload action) |

## How Addonium reads your TOC

- **As data, never as code.** Only `## Key: Value` lines and the file list are read.
- **Encodings:** UTF-8 (with or without BOM), UTF-16 with a BOM, and, for very old files,
  Windows-1252. LF and CRLF line endings both work.
- **Escape codes are stripped for display.** Colours (`|cAARRGGBB…|r`), textures (`|T…|t`) and
  atlas icons (`|A…|a`) are removed from `Title` and `Notes`, and `||` becomes `|`.
- **Localised fields:** `Title-deDE`, `Notes-frFR` and so on are used for that locale, falling
  back to the plain field.
- **If a field appears twice, the first one counts.** Keys are case-insensitive.
- **`## Interface`** may list several versions separated by commas. Entries that aren't numbers
  are ignored.
- **Dependencies:** `## Dependencies` and `## RequiredDeps` are merged; `## OptionalDeps` is read
  separately.
- **Project IDs:** a malformed `X-Curse-Project-ID` or `X-WoWI-ID` (not a number) is ignored, so
  check yours.
- **Grouping and loading hints:** `## X-Part-Of` (or `## Group`) names the addon a folder belongs
  to, and `## AllowLoadGameType` is read as a list.
- **Large TOCs are fine.** Some addons generate TOCs of tens of megabytes as a data store; files up
  to 256 MB are read.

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
