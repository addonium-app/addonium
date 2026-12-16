# ADR-0007: GitHub as primary forge

- **Status:** Accepted (the Codemagic notes are superseded by ADR-0011); the updater-manifest location is superseded by [ADR-0008](0008-updater-endpoint-own-domain.md)
- **Date:** 2026-12-15

## Context
The project started on a private, self-hosted GitLab instance. Several things have since pulled it
towards a public home:

- Addonium is open source under the Apache-2.0 licence. Users need a public place to report bugs,
  follow releases and read the code that handles their API keys.
- Integrators (addon authors) are a first-class audience (see the integrator docs). Their
  ecosystem already lives on GitHub: the BigWigs packager, GitHub Actions release workflows, and
  GitHub Releases as one of our four addon sources.
- Self-update needs release artifacts and an updater manifest that every installed copy can reach.
  A private instance can't serve them.
- Distribution conventions assume public GitHub URLs. These include Tauri's `tauri-action` and its
  `latest.json` updater manifest on GitHub Releases, and Homebrew casks pointing at release assets.
- Codemagic, which builds and signs our macOS releases (ADR-0004), connects to GitHub natively.
  Reaching a private self-hosted instance needed extra networking.
- Public repositories get GitHub's security tooling at no cost: Dependabot alerts and security
  updates, secret scanning with push protection, CodeQL code scanning and private vulnerability
  reporting.

## Decision
- The public repository `addonium-app/addonium` on GitHub is the canonical home for code, issues,
  milestones, pull requests and releases. Tracking is driven with the `gh` CLI.
- Lint, test and docs CI runs on GitHub Actions (Linux). macOS build, signing and notarization stay
  on Codemagic; ADR-0004 is unchanged.
  *Superseded by ADR-0011: macOS release builds also run on GitHub Actions.*
- Releases are published on GitHub Releases: the `.dmg`, the updater bundles and signatures, and a
  `latest.json` manifest in the format the Tauri updater and `tauri-action` use. A Homebrew cask can
  point at the same URLs.
- The documentation site is published from this repository to GitHub Pages at `docs.addonium.app`.
- `main` is protected by a repository ruleset (PRs only, linear history, no force pushes or
  deletion). Only squash merges are allowed.
- The free security tooling listed above is enabled.

## Consequences
- Everything in issues, PRs, commits and comments is public. Secrets, private infrastructure details
  and personal data must never appear there (see `CLAUDE.md`).
- The old GitLab project is retired; nothing was migrated from it.
- Release tooling can follow mainstream Tauri conventions instead of custom hosting.
- We depend on GitHub as a vendor. Git history is portable and issues can be exported, so the
  lock-in is limited to workflows and CI configuration.
- CodeQL default setup does not yet accept Rust through the API. Rust coverage needs either a
  later default-setup update or an advanced-setup workflow (tracked in issue #11).

## Alternatives considered
- **Stay on self-hosted GitLab:** private and unreachable for users, the updater and Codemagic
  without a public mirror, which would mean two sources of truth.
- **Public project on GitLab.com:** viable, but a smaller integrator audience and no `tauri-action`;
  most WoW addon tooling targets GitHub.
- **Codeberg / Forgejo:** a smaller audience, and Codemagic doesn't integrate with them.
