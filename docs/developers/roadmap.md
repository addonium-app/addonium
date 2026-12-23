# Roadmap

Each milestone below exists as a [GitHub milestone](https://github.com/addonium-app/addonium/milestones)
with the same name, and each bullet has a matching issue. Claude Code creates and maintains them with `gh`.

Milestones up to M3 are numbered. Later ones are named after their feature set and listed in the
order they're worked on, each with the release it targets: Addon lifecycle, Sync and importers,
then Launcher and News.

## M0: Foundations
- Cargo workspace + Tauri 2 + Svelte 5/TS scaffold matching the layout in `CLAUDE.md`
- GitHub Actions CI: fmt, clippy, tests, svelte-check, eslint, `mkdocs build --strict`
- Required status checks on the `main-protection` ruleset once CI exists
- Docs published to GitHub Pages at docs.addonium.app
- Project website at addonium.app (separate repo [`addonium-app/website`](https://github.com/addonium-app/website), tracked there): landing, download, privacy policy, terms, `security.txt`, and the updater manifest at `addonium.app/updates/latest.json` (ADR-0008)
- gitleaks pre-commit hook
- macOS release workflow on GitHub Actions (ADR-0011): build, sign (Developer ID Application), notarize, staple, publish
- Tauri updater key wired in (key supplied by the maintainer via CI secrets)
- ADR: DB library choice (ADR-0009)
- Docs: local dev setup, CI and signing pages

## M1: Discovery and parsing
- WoW install discovery on macOS; game version detection from `.build.info` / `.flavor.info`
- TOC parser (encodings, BOMs, multi-TOC files per game version)
- Multi-folder grouping
- Fixtures from real installs
- Docs: integrator TOC page updated with actual behaviour

## M2: Sources and matching
- Source clients: WoWI, GitHub, Wago, CurseForge, Tukui (ADR-0012; synthetic-fixture tests)
- Keychain storage; onboarding sources step
- Matching pipeline (TOC IDs → fingerprint → search) and confidence
- Adoption flow and mapping confirmation UI
- Docs: user onboarding and key how-tos

## M3: Install, update, rollback
- Local DB and migrations
- Atomic install/update, rollback by re-downloading the previous release, or from a kept copy where
  the source keeps no release history (ADR-0014)
- WTF backup rotation, and restoring a backup from Settings (ADR-0015)
- Addons pane: list, statuses, update / update all, update all game versions, channels, pins,
  dependency warnings
- Native Settings… menu; DMG background
- Fixes from the external review of 0.1.3
- Ships in 0.1.4

## Addon lifecycle (target 0.1.5)
Make the core addon lifecycle as solid as possible, with the best UX we can give it.
- Recognise addons you already have, including those other managers know about; hints when an
  addon names a source that's turned off; finding the source of an unmatched addon by hand
- Find new addons: search and install across enabled sources, browse by category and popularity,
  install from a pasted link, install missing libraries
- Keep them updated: changelogs in details, startup checks for the game versions you choose,
  rollback after a first update
- Clean up leftovers of removed addons
- GitLab Releases as a source (ADR-0012), mostly for addons installed from a pasted link
- Docs: user guide for daily use

## Sync and importers (target 0.1.6)
- Per-machine snapshots, machine identity, import with preview, follow and resync (Mirror/Merge),
  forget machine
- Onboarding "Restore from sync folder"
- Sharing an addon list; sharing source keys between machines (spike first)
- More importers: CurseBreaker, LemonUp and others, and reporting an importer that can't read a
  manager's data
- Docs: moving to a new computer, switching managers

## Launcher
After Sync and importers; release not set yet. Formerly M4.
- Traffic-capture notes on Battle.net ↔ Agent (developer docs)
- `--exec` launch; hidden Battle.net start
- Agent client behind a trait; health probe; restart flow
- Launcher pane
- Flag updates made while the game runs ("takes effect after /reload")
- Docs: troubleshooting "Agent not responding"

## News
After Sync and importers; release not set yet. Formerly M5.
- Feed fetching, normalisation, per-game filtering, attribution
- News pane

## Backlog
- Upload action (integrator spec draft exists)
- Windows build and signing
- Linux build
- Native cloud sync APIs
- Screenshots, "Install with Addonium" links, notifications for opted-in automatic actions
- Other issues in the Backlog milestone
