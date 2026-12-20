# Roadmap

Each milestone below exists as a [GitHub milestone](https://github.com/addonium-app/addonium/milestones)
with the same name, and each bullet has a matching issue. Claude Code creates and maintains them with `gh`.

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
- Source clients: WoWI, GitHub, Wago, CurseForge, GitLab, Tukui (ADR-0012; synthetic-fixture tests)
- Keychain storage; onboarding sources step
- Matching pipeline (TOC IDs → fingerprint → search) and confidence
- Adoption flow and mapping confirmation UI
- Docs: user onboarding and key how-tos

## M3: Install, update, rollback
- Local DB and migrations
- Atomic install/update, rollback by re-downloading the previous release (no local version archive)
- WTF backup rotation
- Addons pane: list, statuses, update / update all, channels, pins, dependency warnings, search and install
- Docs: user guide for daily use

## M4: Launcher
- Traffic-capture notes on Battle.net ↔ Agent (developer docs)
- `--exec` launch; hidden Battle.net start
- Agent client behind a trait; health probe; restart flow
- Launcher pane
- Docs: troubleshooting "Agent not responding"

## M5: News
- Feed fetching, normalisation, per-game filtering, attribution
- News pane

## M6: Sync
- Per-machine snapshots, machine identity, import with preview, follow and resync (Mirror/Merge), forget machine
- Onboarding "Restore from sync folder"
- Docs: moving to a new computer

## Backlog
- Upload action (integrator spec draft exists)
- Windows build and signing
- Linux build
- Native cloud sync APIs
