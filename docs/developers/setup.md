# Local development setup

Addonium is developed on **Apple Silicon Macs** running macOS 13 or later.

## Prerequisites

1. **Xcode Command Line Tools** (compilers, `codesign`, `notarytool`):
   ```sh
   xcode-select --install
   ```
2. **Rust** via `rustup`. With Homebrew:
   ```sh
   brew install rustup
   # Homebrew's rustup is keg-only; put its proxies and cargo-installed tools on PATH:
   echo 'export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"' >> ~/.zshrc
   ```
   Open a new terminal. You don't need to pick a version: `rust-toolchain.toml` pins the exact
   toolchain (with `rustfmt` and `clippy`), and `rustup` installs it on first use.
3. **Node.js 26** (see `.nvmrc`), for example `brew install node` or `nvm install`.
4. **Python 3**, only for building these docs.
5. **pre-commit** (`brew install pre-commit`) for the local secret-scanning hook.

## First run

```sh
git clone git@github.com:addonium-app/addonium.git
cd addonium
npm ci          # installs the Tauri CLI and the UI workspace
pre-commit install   # enables the gitleaks hook (blocks commits containing secrets)
npm run dev     # starts Vite and opens the app with hot reload
```

The first `npm run dev` compiles the Rust workspace, which takes a few minutes. Later runs are
incremental.

## Everyday commands

| What | Command |
|---|---|
| Run the app with hot reload | `npm run dev` |
| Rust tests | `cargo test --workspace` |
| Rust lints (as CI runs them) | `cargo clippy --workspace --all-targets -- -D warnings` |
| Rust formatting | `cargo fmt --all` (check: `cargo fmt --all --check`) |
| Dependency audit (advisories, licences, bans) | `cargo deny check` (install: `brew install cargo-deny`) |
| UI type and template checks | `npm run check` |
| UI lint and formatting check | `npm run lint` (fix formatting: `npm run format`) |
| Unsigned local app bundle | `npx tauri build --debug --bundles app` |
| Docs preview | `pip install -r docs/requirements.txt && mkdocs serve` |
| Docs build (as CI runs it) | `mkdocs build --strict` |

All of these must pass before a PR is ready; CI runs the same commands on every PR (see [CI and publishing](ci.md)).

## Where things go

- Logic goes in a crate under `crates/`, with unit tests. `src-tauri` only wires commands (see the
  [architecture overview](architecture.md)).
- A new Tauri command needs a matching typed wrapper in `ui/src/lib/api.ts`. Types it returns live
  in Rust with `#[cfg_attr(test, derive(ts_rs::TS), ts(export))]`; run `cargo test` and commit
  the regenerated `ui/src/lib/bindings/`.
- Behaviour changes update the relevant docs page in the same PR.
- **Dev data:** debug builds (`npm run dev`) keep their state database and default backups in
  `~/Library/Application Support/app.addonium.addonium/dev/`, not next to the installed
  release's. The first run copies the release's `state.db` there (SQLite's backup API; the
  release's file isn't changed), so you start with the same sources and addons. Delete `dev/`
  to start again from the release's data. This matters because migrations only go forward, and
  a release refuses a database written by a newer schema. API keys are in the keychain and are
  shared by both builds.
- `local/` is ignored by git. Use it for private notes and, during early prototyping, recorded
  API responses. Delete recorded responses before committing the code that used them.

## Signed release builds

Signing, notarization and the updater key are covered in the release documentation (planned).
Day-to-day development needs none of them: debug builds run unsigned on your own Mac.
