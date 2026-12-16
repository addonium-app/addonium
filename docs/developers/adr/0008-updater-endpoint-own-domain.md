# ADR-0008: Updater endpoint on our own domain

- **Status:** Accepted
- **Date:** 2026-12-15
- **Supersedes:** the updater-manifest location in [ADR-0007](0007-github-primary-forge.md). Everything else in ADR-0007 stands.

## Context
The Tauri updater's endpoint URL is compiled into every copy of the app we ship, and it can't
change for copies already installed. ADR-0007 put the `latest.json` manifest on GitHub Releases.
That would tie every installed copy, forever, to GitHub's URL scheme and to this repository's
name and owner. Moving forge, renaming the repository or changing release tooling would strand
those users.

We own `addonium.app`. The project website (`addonium-app/website`) is a static site built in
GitHub Actions and served from that domain. It already reads release data from the GitHub API to
render its download page.

## Decision
- The updater endpoint is **`https://addonium.app/updates/latest.json`**. Release channels, if we
  add them, get their own files under `/updates/`.
- The **website build generates** the manifest from the latest published (non-draft, non-prerelease)
  release of `addonium-app/addonium`. It takes the version from the tag, release notes from the
  release body, and the publication date. For each platform it records the updater bundle URL (the
  GitHub Release asset) and the contents of the matching `.sig` asset. The download page uses the
  same data.
- Release binaries stay on GitHub Releases (ADR-0007). Only the manifest moves.
- The website redeploys when a release is published. The release process triggers its deploy
  workflow: `gh workflow run` in the interim local process, and a dispatch from the release workflow
  on GitHub Actions (ADR-0011).
  A daily scheduled build and manual runs are safety nets.
- If there is no release, or a release lacks valid updater assets, **no manifest is published**
  (HTTP 404). The app treats a failed check as "no update" and stays quiet.

## Consequences
- Hosting can move (another static host or CDN) without breaking installed copies; only DNS changes.
- Integrity doesn't depend on the host: every bundle is verified against the updater public key
  (ADR-0004). Someone who controlled the domain could withhold updates, but couldn't ship a
  malicious one.
- The domain is now critical infrastructure. Keep auto-renewal and registrar lock on, and consider
  DNSSEC.
- When automatic checks are enabled, they contact `addonium.app`, which is hosted on GitHub Pages.
  GitHub may log the requester's IP address. The privacy policy says so. We run no analytics.
- A release reaches updaters only after the website redeploys, so the release checklist must
  include that trigger.
- This is static hosting, not a server we operate, so ADR-0001's "we run no server" still holds.

## Alternatives considered
- **`releases/latest/download/latest.json` on GitHub (ADR-0007 as written):** simplest, but couples
  every installed copy to GitHub URLs permanently.
- **Our own update server or CDN configuration:** more infrastructure to run for no added benefit
  at this scale.
- **The release pipeline commits the manifest into the website repo:** needs a write token in the
  release pipeline and creates a second source of truth. Generating it at build time keeps GitHub
  Releases as the single source.
