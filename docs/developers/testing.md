# Testing

Every layer below runs locally. All of them except fuzzing and the real-install tests run in CI on
every pull request.

## Unit tests

`cargo test --workspace`. Logic lives in the `crates/*` workspace members, each with its own tests:

- **Parsers** (`.build.info`, `.flavor.info`, TOC) test well-formed, malformed and junk input.
  Malformed input must give an error or a degraded result, never a panic.
- **Filesystem code** (discovery, scanning, the state database) runs against temporary
  directories (`tempfile`), never your real files.
- **The state database** tests migrations, reopening, a too-new schema and a failing migration.

## Fixtures

Real-world shaped samples under `fixtures/`, used by the parser and grouping tests:

- `fixtures/toc/`: TOC files covering encodings, BOMs, CRLF, interface lists, escape codes,
  locales, dependencies and IDs, malformed and empty files.
- `fixtures/addons/grouping/`: a synthetic `Interface/AddOns` tree covering every grouping rule,
  plus regression cases.

Rules (also in `fixtures/README.md`):

- **Synthetic, not copied.** Fixtures reproduce patterns seen on real installs, with fictional
  content. Addon files belong to their authors. Each folder has a `SOURCE.md`.
- **Every bug gets a fixture** and a test that fails without the fix. When adding one, check that it
  does: temporarily revert the fix and watch the test fail.
- **No recorded API responses** in the repository; see `CLAUDE.md`.

## Tests against a real install (opt-in)

A few tests are marked `#[ignore]` and only run when you point them at a real World of Warcraft
install. They only read files.

```sh
export ADDONIUM_WOW_ROOT="/Applications/World of Warcraft"
cargo test -p addonium-launcher -- --ignored --nocapture   # discovery
cargo test -p addonium-toc -- --ignored --nocapture        # parse every TOC, TOC choice, grouping
```

They print what they found, which is useful for spotting behaviour that doesn't match the game.

## Live API tests (opt-in)

Source clients are tested against a local mock server with synthetic responses. A few `#[ignore]`d
tests talk to the real APIs, with keys read from 1Password only for that run:

```sh
ADDONIUM_CF_KEY="$(op read 'op://Addonium/Addonium CF API key/password')" \
  cargo test -p addonium-sources -- --ignored --nocapture
```

The Wago client test reads `ADDONIUM_WAGO_KEY` the same way
(`op://Addonium/Addonium Wago API key/password`). `live_matching` uses Wago too when that variable
is set.

They never run in CI, and they never print keys. The WoWInterface test needs no key and runs with
`--ignored` alone (`cargo test -p addonium-sources wowinterface_client -- --ignored --nocapture`).

CurseForge fingerprints have two opt-in helpers in `addonium-matching`:

```sh
# Fingerprint every folder of a real install and check them against CurseForge
ADDONIUM_WOW_ROOT="/Applications/World of Warcraft" \
ADDONIUM_CF_KEY="$(op read 'op://Addonium/Addonium CF API key/password')" \
  cargo test -p addonium-matching curseforge_exact -- --ignored --nocapture

# Print the fingerprints of the folders in a directory, e.g. an unpacked release zip
ADDONIUM_FP_DIR=path/to/unpacked cargo test -p addonium-matching print_fingerprints -- --ignored --nocapture
```

The whole matching pipeline (scan, fingerprints, CurseForge, WoWInterface, name search) can be run
against a real install the same way, with `live_matching` in place of `curseforge_exact`.

A folder counts as recognised only when a returned **World of Warcraft** file has a module with the
folder's name and fingerprint. The lookup also matches whole-file fingerprints from other games, so
its `exactFingerprints` list alone isn't trusted.

The Keychain store has an opt-in test that writes, reads, replaces and deletes a real login
Keychain entry under a throwaway service name (`app.addonium.addonium.test-<pid>`), cleaning up
after itself:

```sh
cargo test -p addonium-sources real_keychain -- --ignored
```

## Generated TypeScript bindings

`cargo test` regenerates `ui/src/lib/bindings/`. CI fails if the committed bindings differ, so
commit them with the Rust change.

## Fuzzing

The parsers are fuzzed with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (libFuzzer).
The `fuzz/` crate sits outside the main workspace because it needs a **nightly** toolchain.

| Target | What it checks |
|---|---|
| `toc_parse` | Any bytes as a TOC file: parsing and every accessor never panic |
| `toc_select` | Version parsing, client family and TOC choice; the choice is always one of the offered files |
| `escapes` | Escape-code stripping never panics or grows the text |
| `build_info` | `.build.info` parsing; every returned row has a product |
| `flavor_info` | `.flavor.info` parsing; a product is non-empty and trimmed |

Run locally:

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked
cd fuzz
cargo +nightly fuzz run toc_parse corpus/toc_parse ../fixtures/toc -- -max_total_time=300
cargo +nightly fuzz run build_info corpus/build_info seeds/build_info -- -max_total_time=300
```

The first directory is the working corpus (git-ignored). The others are read-only seeds:
`fixtures/toc/` for the TOC targets, `fuzz/seeds/<target>/` for the rest.

**In CI**, `.github/workflows/fuzz.yml` runs every target for 5 minutes each week, and on demand
(Actions → Fuzz → Run workflow, with a configurable duration). Crashing inputs are uploaded as
artifacts.

**When a crash is found:** reproduce it with `cargo +nightly fuzz run <target> <artifact>`,
minimise it with `cargo +nightly fuzz tmin <target> <artifact>`, fix the bug, and add the minimised
input as a fixture with a regression test in the crate's normal (stable) tests.
