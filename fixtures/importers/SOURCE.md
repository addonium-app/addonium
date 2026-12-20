# Synthetic addon-manager records

Hand-written files shaped like the local data of other addon managers, for the importer tests in
`addonium-matching` (#105). **Not copied from a real machine:** every addon, ID, path and value is
invented. `{WOW}` is replaced by the test with a temporary WoW install path.

| Folder | Shape of |
|---|---|
| `wowup/` | WowUp's `addons.json` (Wago, WowUpHub with a Wago ID, GitHub with a repository URL, Unknown, TukUI-only records) and `preferences.json` with `wow_installations` as a list. It also holds a decoy `addon_providers` setting that the importer must never read. |
| `wowupcf/` | WowUp-CF's files, with `wow_installations` stored as a JSON string |
| `instawow/` | instawow's data folder: a top-level `config.json` with decoy access tokens the importer must never read, and two profiles (`Retail`, `Forever`) with `config.json` and the rows of their package database as SQL (`db.sql`). The test builds each `db.sqlite` from `schema.sql`, instawow's version-1 schema, plus `db.sql`. Rows cover CurseForge (`<name>_<file ID>` versions, a package with no folders), GitHub (numeric ID, `owner/repo` slug), Wago, WoWInterface and an unsupported Tukui package. |

Licence: CC0. These files are synthetic test data.
