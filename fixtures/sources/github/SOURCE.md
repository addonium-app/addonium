# Synthetic GitHub API responses

Hand-written JSON shaped like responses from `api.github.com` and a BigWigs packager
`release.json`, for `addonium-sources` tests. **Not recorded from the API:** the repository,
owner, IDs and files are invented. `{web}` is replaced with the test download server's address.

| File | Shape of |
|---|---|
| `repo.json` | `GET /repos/{owner}/{repo}` |
| `releases.json` | `GET /repos/{owner}/{repo}/releases`: a draft, a release with a `release.json` manifest, a prerelease and an older release with game versions in file names, `-nolib` and source-only files, and an upload still in progress |
| `release.json` | The packager's manifest: one file for Retail and Mists, one for Classic Era, a `nolib` file |

Licence: CC0. These files are synthetic test data.
