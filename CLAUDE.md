# CLAUDE.md — working rules for this repository

This file is the contract between the maintainer and Claude Code. Read it at the start of every session.
The product spec lives in `docs/developers/spec.md`; architectural decisions live in `docs/developers/adr/`.
Do not relitigate an accepted ADR silently — if you think one is wrong, say so and propose a superseding ADR.

## Project in one paragraph

A macOS-first desktop addon manager and launcher for World of Warcraft. It manages addons from
CurseForge, Wago Addons, WoWInterface and GitHub Releases in one client using the user's own API keys,
launches the game through the official Battle.net client, reports patch status via the Blizzard Agent,
shows game news, and exports per-machine state snapshots to a user-chosen sync folder.
Windows and Linux come later; nothing in v1 may make them harder.

## Stack

- **Shell:** Tauri 2
- **Frontend:** Svelte 5 + TypeScript (strict), Vite
- **Core:** Rust (stable), organised as a Cargo workspace
- **Local DB:** SQLite (sqlx or rusqlite — decide in M0, record as ADR)
- **Secrets:** OS keychain via the `keyring` crate. Never in SQLite, never in config files, never in logs.
- **Docs:** MkDocs (Material theme) from `/docs`, published to GitHub Pages at docs.addonium.app
- **VCS / tracking:** GitHub, public repo `addonium-app/addonium`, driven with the `gh` CLI (ADR-0007)
- **CI:** GitHub Actions for lint/test/docs on Linux; Codemagic (cloud macOS) for macOS build, signing and notarization
- **Releases:** GitHub Releases host the `.dmg` and the Tauri updater artifacts

## Layout (target)

```
/src-tauri          Tauri app crate — thin command layer only
/crates/core        domain types, state DB, sync snapshots
/crates/toc         TOC parsing, addon folder grouping
/crates/sources     source clients: curseforge, wago, wowi, github
/crates/matching    fingerprinting + matching pipeline
/crates/install     download, verify, atomic install, rollback, WTF backup
/crates/launcher    Battle.net --exec, Blizzard Agent client + watchdog
/crates/news        feed fetching and normalisation
/crates/svparse     SavedVariables Lua-table parser (data only)
/ui                 Svelte app
/docs               MkDocs site (see Documentation rules)
/fixtures           real-world TOC / SavedVariables / zip samples for tests
```

Tauri commands must stay thin: validate input, call a crate, map errors. All logic lives in crates with unit tests.

## Hard rules (non-negotiable)

1. **Never execute Lua.** SavedVariables and TOC files are parsed as data with a strict parser. No `mlua`, no embedded interpreter.
2. **Never modify Blizzard game files** (CASC data, `.build.info`, executables). We only write inside `Interface/AddOns` and our own backup locations under `WTF` copies.
3. **Never handle Battle.net credentials.** Login and patching are delegated to Battle.net and the Blizzard Agent. We send commands; they act.
4. **No proxy service.** Every API call goes from the client to the source using the user's own key.
5. **Keys only in the keychain.** Never print, log, serialise, or export them. Redact in error messages.
6. **Respect `allowModDistribution`.** If CurseForge withholds a download URL, never scrape or work around it on CurseForge. Offering the same addon from another source its author publishes to is the intended fallback, not a workaround (spec §4). If no enabled source can deliver it, show an explanatory state.
7. **Atomic writes everywhere:** write to temp, verify, rename. Applies to addon installs, DB snapshots and sync files.
8. **No telemetry.** The app sends nothing anywhere except the calls the user's actions or explicitly chosen settings require. In v1 the only such setting is the automatic update check chosen during onboarding; installing an update always needs the user's confirmation.

## Git and commit rules

- **Never add AI attribution to commits, pull requests, issues, or comments.** No `Co-Authored-By` trailers, no "Generated with Claude Code" footers, no session links. This is also enforced in `.claude/settings.json`; do not override it.
- Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`, `ci:`), imperative mood, ≤72-char subject.
- Reference the GitHub issue in the body: `Refs #12` while in progress, `Closes #12` on the commit/PR that finishes it.
- One logical change per commit. Docs updates go in the same commit as the code they describe.
- Work on feature branches (`<issue-number>-short-slug`), merge via PR. Never push directly to `main`.
- PRs are **squash-merged** (the only merge method enabled). The squash commit uses the PR title and body, so the PR title must be a valid Conventional Commit subject and the body must carry `Closes #N`.
- The `main-protection` ruleset blocks direct pushes, force pushes and deletion of `main` and requires linear history. Never force-push.

## GitHub workflow (via `gh`)

The repository is `addonium-app/addonium` on GitHub; `gh` is already authenticated. Use `gh` for all tracking — do not ask the maintainer to create issues by hand.

- **The repo is public.** Everything written in issues, PRs, commits and comments is world-readable: no secrets, private hostnames, internal infrastructure details or personal data.
- **Milestones** mirror `docs/developers/roadmap.md` (M0…M6, then Backlog). `gh` has no milestone subcommand: list and create them with `gh api repos/addonium-app/addonium/milestones`. Create any that are missing at the start of work.
- **Issues:** before starting a piece of work, find or create its issue (`gh issue create --milestone … --label …`) with a short description, acceptance criteria as a checklist, milestone, and labels.
- **Labels (scoped, one colour per scope):** `type:feature|bug|chore|docs|spike`, `area:ui|core|sources|matching|install|launcher|news|sync|ci|docs`, `prio:high|medium|low`. Don't add labels outside these scopes without asking.
- Keep issues current: tick checklist items as you go, comment on notable decisions, close via PR.
- Discovered work that is out of scope for the current issue → new issue in the right milestone (or Backlog), never silent scope creep.
- At the end of each session, post a short progress comment on every issue you touched.

## Documentation rules

`/docs` is an MkDocs site with three audiences, kept strictly separate:

| Section | Audience | Contains |
|---|---|---|
| `docs/users/` | End users | Install, onboarding, getting API keys, daily use, sync, troubleshooting, FAQ |
| `docs/integrators/` | Addon authors / integrators | Supported TOC fields, upload action spec, matching behaviour, how to make an addon "first-class" |
| `docs/developers/` | Contributors | Spec, ADRs, architecture, crate overviews, build/sign/release, testing |

- **Every change that alters behaviour, configuration, a TOC field, a UI flow, or the build must update the relevant docs page in the same commit.** No "docs later".
- Keep `mkdocs.yml` `nav` in sync when adding/removing pages.
- `mkdocs build --strict` must pass in CI.
- User docs are written for non-technical players: short sentences, screenshots placeholders marked `<!-- screenshot: ... -->`.
- New architectural decisions → new ADR in `docs/developers/adr/` using the template, linked from the ADR index.

## Testing

- Parsers (`toc`, `svparse`, fingerprinting) are tested against real fixtures in `/fixtures`; add a fixture for every bug found.
- Network clients are tested against **synthetic** fixtures shaped like real responses; no live API calls in CI.
- During early prototyping, real API responses may be recorded under `local/` (ignored by git) to save bandwidth. They must be **deleted before the work is committed** and never enter the repository. CurseForge's terms prohibit caching its API data.
- Filesystem operations are tested in temp dirs, including interrupted-write scenarios.
- `cargo clippy -- -D warnings`, `cargo fmt --check`, `svelte-check`, `eslint`, and `mkdocs build --strict` must pass before a PR is ready.

## Working style

- Start each milestone in plan mode; post the plan as a comment on the milestone's tracking issue before coding.
- Prefer small, reviewable PRs.
- When the spec is ambiguous, ask — or record the assumption in the issue and proceed if it is cheap to reverse.
- If you are guessing about an undocumented Blizzard behaviour (Agent API, `--exec` arguments), say so in code comments and docs, and isolate it behind a trait so it can be replaced.
