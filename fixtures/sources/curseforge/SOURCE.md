# Synthetic CurseForge API responses

Hand-written JSON shaped like responses from `api.curseforge.com` (as documented by CurseForge for
Studios), for `addonium-sources` tests. **Not recorded from the API:** every project, file, author,
URL and fingerprint is invented. IDs use the unused 700000–900999 range.

| File | Shape of |
|---|---|
| `mod.json` | `GET /v1/mods/{id}` |
| `mods.json` | `POST /v1/mods`: allowed, withheld (`allowModDistribution: false`), unrestricted (`null`), and a non-WoW project |
| `files.json` | `GET /v1/mods/{id}/files`: stable/beta/alpha, an unavailable file, a withheld file (`downloadUrl: null`) |
| `search.json` | `GET /v1/mods/search` |
| `fingerprints.json` | `POST /v1/fingerprints/1`: an exact match, a collision with another game's file, a partial match, and a module whose fingerprint matches under another name |

Licence: CC0. These files are synthetic test data.
