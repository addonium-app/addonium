# CI and publishing

How changes are checked, and how releases and the documentation are published.

## Branch protection (`main-protection` ruleset)

`main` is protected by a repository ruleset. Repository admins can bypass it; nobody else can.

- Changes land only through a **pull request**, merged with **squash** (the only method enabled).
  No approving review is required, which suits a single maintainer.
- **Linear history**, **signed commits** (GitHub signs squash merges itself), no force pushes,
  no branch deletion.
- **Required status checks:** the five CI jobs below (`rust: fmt`, `rust: clippy + test`,
  `rust: deny`, `ui: lint + check + build`, `docs: mkdocs strict`). A PR can't merge until all of
  them pass.
- Branches **don't** have to be up to date with `main` before merging (the "strict" policy is off).
  Squash merges and a small team make that safe for now; turn it on if merge skew ever bites.
- **CodeQL** (default setup: Rust, JavaScript/TypeScript, Actions) runs on every PR and reports
  findings, but isn't a required check: it takes several minutes and its alerts are triaged in the
  Security tab.

Renaming a CI job breaks the required check of the same name. Update the ruleset in the same PR.

## Pull request checks (GitHub Actions)

`.github/workflows/ci.yml` runs on every pull request and on pushes to `main`, on Linux runners.
Every job must pass before a PR is ready, and the same commands work locally:

| Job | What it runs | Locally |
|---|---|---|
| `rust: fmt` | `cargo fmt --all --check` | same |
| `rust: clippy + test` | `cargo clippy --workspace --all-targets --locked -- -D warnings`, then `cargo test --workspace --locked` | same |
| `rust: deny` | `cargo deny --locked check`: security advisories, licences (permissive, Apache-2.0-compatible allow-list), bans, sources | `brew install cargo-deny`, then same |
| `ui: lint + check + build` | `npm run lint` (ESLint + Prettier), `npm run check` (svelte-check, zero warnings), `vite build` | same |
| `docs: mkdocs strict` | `mkdocs build --strict` with `docs/requirements.txt` | same |

Notes:

- **Bans enforce hard rule 1.** `deny.toml` bans Lua interpreter crates (`mlua`, `rlua`, `lua-src`,
  `luajit-src`, …), so a dependency that would embed Lua fails CI, even transitively.
- **Licences:** the allow-list in `deny.toml` contains only licences actually in the tree. Adding
  a dependency with a new licence fails `rust: deny` until the licence is reviewed and added.
- **Linux, not macOS:** CI checks the code on Ubuntu, which also keeps the code portable
  (ADR-0006). The Rust job installs Tauri's GTK/WebKitGTK build dependencies. Because
  `tauri::generate_context!` embeds the frontend at compile time, it compiles against a one-line stub
  `ui/dist/index.html` instead of a real UI build.
- **Toolchain:** `rust-toolchain.toml` pins the exact Rust version; `rustup` installs it in CI and
  locally on first use. Node comes from `.nvmrc`, docs tooling from `docs/requirements.txt`.
- **No npm install scripts:** the UI job runs `npm ci --ignore-scripts`, so a compromised package
  can't run code at install time. The only package with an install script is `fsevents`, which is
  optional and macOS-only. A new dependency that needs its install script would have to be
  reviewed and the flag reconsidered.
- Superseded runs on the same branch are cancelled; workflows get read-only repository access.

## Release workflow

`.github/workflows/release.yml` builds and publishes macOS releases (ADR-0011). It runs
`scripts/release-macos.sh`, the same script as local builds. The steps for cutting a release,
what the script checks and the secrets it uses are in [Signing](signing.md#releases).

| Trigger | Job | What it does |
|---|---|---|
| A pushed `v*` tag | `macOS: build, sign, notarize` | Builds on `macos-15` (Apple Silicon), signs, notarizes, staples, verifies, then publishes the release and runs the website's deploy workflow, so the updater manifest lists it (ADR-0008) |
| Manual run (Actions → Release → Run workflow), mode `rehearse` | the same job | The same build and checks, no release: tests the setup |

A release needs one approval: publishing and the website deploy run in the approved job, after
every check passed.

**The `release` environment** guards the job:

- **Approval:** the maintainer approves each run (Review deployments). Self-review is allowed,
  since there's one maintainer.
- **Allowed refs:** `v*` tags, plus `main` for rehearsals. Pull requests, including from forks,
  can't use it, so they never see the signing secrets.
- **No admin bypass.**
- **Secrets and variables** by name: see the inventory in [Signing](signing.md#secrets-inventory).

Hardening: actions pinned to commit SHAs, `persist-credentials: false`, read-only token except
for creating and publishing the release (`contents: write`), no build caches, secrets passed only to the step
that needs them, never echoed (the script never traces), and the certificate kept in a temporary
keychain deleted at the end of the job. Review the logs whenever the workflow changes.

A tag runs the workflow file as it is at the tagged commit.

## Documentation site

The site you're reading is built with MkDocs (Material theme) from `/docs` and published to
**GitHub Pages at [docs.addonium.app](https://docs.addonium.app)**.

- **Follows releases, not `main`** (#222): the public site is the guide to the app people can
  download, so it's built from the latest release tag. Pages describing features merged since
  then go live with the next release. Contributors read the current docs in the repository.
- **Workflow:** `.github/workflows/docs.yml` runs only on demand. Publishing a release starts it
  for that tag (`scripts/release-macos.sh publish`); to redeploy by hand, run
  `gh workflow run docs.yml` (the latest release) or `gh workflow run docs.yml -f tag=vX.Y.Z`. It
  runs from `main`, which the `github-pages` environment allows. It doesn't build anything: the
  release workflow makes the site from its tag and attaches it to the release as
  `addonium-docs-X.Y.Z.tar.gz`, with a provenance attestation (see
  [Signing and updates](signing.md)). This workflow downloads that file, verifies the attestation
  (signed by `release.yml` for that tag), refuses archives with links or paths outside the site,
  and deploys it. So no code from a tag runs in `main`'s context, where it could plant something
  in a cache `main`'s workflows share, and a file swapped on the release later is refused.
- **Releases without an attestation:** v0.1.3 predates this; its docs file was built from the tag
  by hand. Such a release deploys only with the file's SHA-256 given explicitly:
  `gh workflow run docs.yml -f tag=v0.1.3 -f sha256=<hash>`.
- **Build:** `mkdocs build --strict` with versions pinned in `docs/requirements.txt`. MkDocs stays on
  1.x because Material for MkDocs doesn't support MkDocs 2.
- **Look:** `docs/stylesheets/brand.css` gives Material the brand colours, Space Grotesk headings
  and addonium.app's dark header, in light and dark mode following the system (#231). The brand
  lives in `assets/brand`, and `npm run brand` copies the docs' lockup and font into
  `docs/assets/brand`. The website derives its styles from the same brand, so a brand change
  means updating both; the docs skin stays in this repo, next to the docs it styles.
- **Deploy:** `actions/upload-pages-artifact` + `actions/deploy-pages`. The Pages source is
  "GitHub Actions", so there's no `gh-pages` branch.
- **Smoke test:** after each deploy the workflow fetches the home page, the developer guide and the
  TOC fields page from the live site, and fails if they don't serve the docs.
- **Domain:** `docs.addonium.app` is a `CNAME` to `addonium-app.github.io`. The domain is verified
  for the `addonium-app` org (which prevents takeover), and HTTPS is enforced.
- **Pull requests** don't deploy. CI builds the docs with `--strict` so broken links or nav entries
  fail before merge.

Preview locally with `pip install -r docs/requirements.txt && mkdocs serve`.

## Fuzzing (weekly)

`.github/workflows/fuzz.yml` fuzzes the parsers on a nightly toolchain every Monday, and on demand
from the Actions tab. It's separate from the PR checks above, which stay on the pinned stable
toolchain. Crashing inputs are uploaded as artifacts. See [Testing](testing.md#fuzzing).

## Secret scanning

Secrets are caught in two places:

- **Locally, before commit:** a [gitleaks](https://github.com/gitleaks/gitleaks) pre-commit hook
  (`.pre-commit-config.yaml`, pinned release) scans staged changes. Enable it once per clone with
  `pre-commit install`. If it flags something that really isn't a secret, prefer rewording the test
  data; a `.gitleaks.toml` allowlist entry needs a comment explaining why.
- **On GitHub, at push:** secret scanning with push protection is enabled for the repository and
  rejects pushes containing known token formats.

## Pinned actions

Third-party actions are pinned to full commit SHAs with the release tag in a comment, for example
`actions/checkout@<sha> # v7.0.1`. Dependabot (`github-actions` ecosystem) proposes updates weekly.
For every ecosystem (cargo, npm, actions) it waits 7 days after a release before proposing it, so a
malicious release is usually found and pulled first. Security updates aren't delayed.
