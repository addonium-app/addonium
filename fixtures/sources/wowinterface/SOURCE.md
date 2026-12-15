# Synthetic WoWInterface API responses

Hand-written JSON shaped like responses from `api.mmoui.com/v4/game/WOW/` (the public WoWInterface
API), for `addonium-sources` tests. **Not recorded from the API:** every project, author, URL and
checksum is invented. IDs use the unused 90000–99999 range.

| File | Shape of |
|---|---|
| `filelist.json` | `filelist.json`: entries declaring compatibility through `apiVersion` (including a `#######` placeholder), through `gameVersions`, through an old retail version, and not at all; an entry with `null` where lists and strings are expected (seen on the live API) |
| `filedetails.json` | `filedetails/{id}.json` (a one-element list) |

Licence: CC0. These files are synthetic test data.
