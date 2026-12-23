# Synthetic GitLab API responses

Hand-written JSON shaped like responses from the gitlab.com REST API (`/api/v4`) and a BigWigs
packager `release.json`, for `addonium-sources` tests. **Not recorded from the API:** the
groups, project, IDs and files are invented. `{web}` is replaced with the test download
server's address, and `{elsewhere}` with another host's.

| File | Shape of |
|---|---|
| `project.json` | `GET /projects/:path` for a project in a subgroup |
| `releases.json` | `GET /projects/:path/releases`: an upcoming release, a release with a `release.json` manifest, links on another host, an image link, and generated source archives (never used), a beta named in its tag, and an older release with game versions in file names |
| `release.json` | The packager's manifest: one file for Retail and Mists, one for Classic Era |

Licence: CC0. These files are synthetic test data.
