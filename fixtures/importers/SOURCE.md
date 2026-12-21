# Synthetic addon-manager records

Hand-written files shaped like the local data of other addon managers, for the importer tests in
`addonium-matching` (#105). **Not copied from a real machine:** every addon, ID, path and value is
invented. `{WOW}` is replaced by the test with a temporary WoW install path.

| Folder | Shape of |
|---|---|
| `wowup/` | WowUp's `addons.json` (Wago, WowUpHub with a Wago ID, GitHub with a repository URL, Unknown and TukUI records) and `preferences.json` with `wow_installations` as a list. It also holds a decoy `addon_providers` setting that the importer must never read. |
| `wowupcf/` | WowUp-CF's files, with `wow_installations` stored as a JSON string |
| `wagoapp/` | The Wago App: its `config.json` (`state.gameInstallation.wowPath` plus other settings the importer ignores), and `game/`, copied into the test's WoW install, with the `.wago` files it leaves in addon folders. `_retail_` has a two-folder addon sharing one ID, a single-folder addon, a malformed `.wago`, one with an ID that isn't a Wago ID, and a folder with no `.wago`; `_forever_` has an older build of the same addon. |
| `curseforgeapp/` | The CurseForge app's `agent/GameInstances/AddonGameInstance.json`: one WoW install (`_forever_`) with an addon the app installed (two folders, decoy download URLs and file paths), a recognised addon on the beta channel with a version, a fuzzy match, an addon without a file and one whose folder name escapes the AddOns folder (all three skipped), and another game's install (skipped). |
| `instawow/` | instawow's data folder: a top-level `config.json` with decoy access tokens the importer must never read, and two profiles (`Retail`, `Forever`) with `config.json` and the rows of their package database as SQL (`db.sql`). The test builds each `db.sqlite` from `schema.sql`, instawow's version-1 schema, plus `db.sql`. Rows cover CurseForge (`<name>_<file ID>` versions, a package with no folders), GitHub (numeric ID, `owner/repo` slug), Wago, WoWInterface and Tukui. |
| `cursebreaker/` | CurseBreaker's file in each game version folder, copied into the test's WoW install: `_retail_/WTF/CurseBreaker.json` with Wago (by slug, beta), WoWInterface, GitHub and Tukui (`ElvUI`, alpha) entries, plus entries the importer skips (`:dev`, a CurseForge URL, no folders, a non-string URL, a hostile Wago slug, a folder escaping the AddOns folder, folders named `.`, `..`, hidden or with control characters) and decoy keys and account names it must never read; `_forever_/CurseBreaker.json` in the old location, with a legacy `Development: true`, a numeric version and a duplicated folder. Shaped after CurseBreaker's source (`CB/Core.py`); no real install was sampled. |

Licence: CC0. These files are synthetic test data.
