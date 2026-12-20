# ADR-0012: GitLab Releases and Tukui as sources

- **Status:** Accepted
- **Date:** 2026-12-20

## Context
The spec named four sources: CurseForge, Wago Addons, WoWInterface and GitHub Releases. Some addons
live elsewhere. Some authors publish on GitLab. ElvUI and Tukui, two popular UI replacements, are
distributed by tukui.org and are on none of the four.

What we found when looking at the two:

- **GitLab** has a releases API much like GitHub's: `GET /api/v4/projects/:id/releases`, where the
  id can be the URL-encoded `namespace/project` path. Uploaded files are in `assets.links`. GitLab
  also lists generated source archives in `assets.sources`. Anonymous calls on gitlab.com are
  limited to 60 per hour per IP. A personal access token with `read_api` raises that, sent as
  `PRIVATE-TOKEN`. There is no prerelease flag. `upcoming_release` marks releases dated in the
  future.
- **Tukui** has a small API at `api.tukui.org/v1`. It lists exactly two addons, ElvUI (`id -2`) and
  Tukui (`id -1`), with their folders (`directories`), supported patches (`patch`) and a download
  URL that carries a per-request token. There's no key, no checksum, and no flavour field. **The
  API root states that using it needs permission from Tukui staff.** ElvUI's TOC declares
  `X-Tukui-ProjectID: -2` and `X-Tukui-ProjectFolders`.
- **Source archives aren't installable.** ElvUI's GitHub repository has tags but no releases, and
  its tag archive lacks the libraries its packager fetches (`.pkgmeta` externals). It also still
  contains `@project-version@` placeholders. Many addons are built the same way, so an archive of a
  tag isn't the addon a player would install.

## Decision
1. **Six sources:** CurseForge, Wago Addons, WoWInterface, GitHub Releases, **GitLab Releases** and
   **Tukui**. Each is a `SourceClient` on the shared `Http` stack (ADR-0010). There's still no bias
   between sources, and the user's order decides.
2. **GitHub and GitLab share a forge-releases layer.** A project is a repository path. Releases are
   read newest first. Assets are chosen by the same rules for both: the BigWigs packager's
   `release.json` when present, otherwise zip assets named for a game version, skipping `-nolib`.
   The channel comes from GitHub's prerelease flag, otherwise from the tag or name. Matching is
   through hints (the CurseForge project's source link) and manual entry by repository URL. Neither
   forge is searched by name.
3. **Only uploaded release files are installed.** This rules out generated source archives
   (GitHub's zipball, GitLab's `assets.sources`) and tags without a release. A repository with
   nothing installable says so.
4. **GitLab means gitlab.com for now.** It has one optional token in the Keychain. Self-hosted
   instances would need a token per host and user-entered hostnames, so they wait until someone
   asks.
5. **Tukui ships only once Tukui staff grant permission.** The client is built now and offered
   in **development builds only** (`Source::available` is `cfg!(debug_assertions)` for Tukui), so
   it can be developed and tested. Release builds list it as coming soon, can't turn it on, and
   build no Tukui client even if a setting says it's on. Shipping it is a one-line change once
   permission is granted (maintainer decision, amended 2026-12-20). **Granted 2026-12-21:** Tukui
   staff allowed the use of their API, asking for a proper User-Agent, and release builds offer
   Tukui (#143). Its client matches on
   `X-Tukui-ProjectID` and the API's folder list, and maps `patch` versions to client families
   through their interface numbers. Download URLs are fetched fresh for every install and never
   stored. Tukui offers no checksum, so integrity rests on TLS and on the zip's contents passing the
   install checks.
6. **Default order for new setups:** Tukui → CurseForge → Wago Addons → WoWInterface → GitHub
   Releases → GitLab Releases. An addon comes from the highest-ranked enabled source that has a
   confirmed match and a downloadable release for the game version, as before (spec §4). Tukui's
   catalogue is only ElvUI and Tukui, so putting it first changes nothing for other addons and
   needs no ElvUI-specific rule. **Existing setups keep their order.** Sources they don't list yet
   are added at the end, turned off.
7. **What the Wago App offers isn't what Wago's API offers.** The Wago desktop app installs ElvUI,
   but Addonium uses the personal Wago API key, and only what that API returns counts. Matching
   never assumes Wago can deliver an addon because the Wago App can.

## Consequences
- The GitHub client (#92) is written so GitLab (#142) is mostly a second backend.
- Players with ElvUI get it managed in a release once Tukui agrees (#143; granted 2026-12-21).
  Until then ElvUI shows as unmatched in releases, not as something we install from a broken
  archive.
- Two more toggles in the onboarding sources step, both needing no key.
- New setups get Tukui first; nobody's existing order changes.
- The spec's source list, `CLAUDE.md` and the roadmap name six sources.

## Alternatives considered
- **ElvUI from GitHub tags:** no permission needed, but the archive is missing its libraries and
  would install a broken addon.
- **GitHub's code search to find forge projects by name:** noisy, rate-limited and needs a token.
  The source link and manual entry are precise.
- **Self-hosted GitLab now:** more setup and token handling for a case nobody has asked for yet.
