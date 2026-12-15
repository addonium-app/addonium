# Synthetic Wago Addons API responses

Hand-written JSON shaped like responses from `addons.wago.io/api/external` (verified live, #91), for
`addonium-sources` tests. **Not recorded from the API:** every project, release, author, hash,
URL and token is invented.

| File | Shape of |
|---|---|
| `addon.json` | `GET /api/external/addons/{id}?game_version=…`: stable and beta releases, `supported_<type>_patches` |
| `search.json` | `GET /api/external/addons/_search` |
| `match.json` | `POST /api/external/addons/_match`: a project whose modules match two folders (one hash differs), and one whose module hash matches a folder of another name; cross-source IDs as a string and a number |

Licence: CC0. These files are synthetic test data.
