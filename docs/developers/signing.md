# Signing, notarization and updates

How release builds are trusted: by macOS (Developer ID signing and notarization) and by installed
copies of Addonium (the updater key). Apple signing and notarization are documented here when the
release pipelines land (#45 interim local builds, #7 the release workflow on GitHub Actions,
ADR-0011).

## Updates

### How it works

- Installed copies check **`https://addonium.app/updates/latest.json`** (ADR-0008). The website
  build generates that file from the latest published GitHub Release. The release bundles
  themselves are downloaded from GitHub Releases.
- Every bundle is signed with **our updater key**. The app verifies the signature against the
  **public key compiled into it** (`plugins.updater.pubkey` in `src-tauri/tauri.conf.json`) before
  installing anything. Whoever serves the manifest can't make the app install a bundle we didn't
  sign.
- Checks only happen when the user asks (Settings → Software update), or later when they have
  turned on automatic checks during onboarding (#46). Installing always needs a click (spec §9).
- A missing manifest (no release yet, HTTP 404) counts as "no update". Only real network failures
  are reported as errors.
- The update logic lives in Rust (`check_for_update` / `install_update` in `src-tauri`). The UI has
  no updater permissions of its own.

### The updater key

- Generated once with `tauri signer generate`. The **private key and its password** live in the
  maintainer's 1Password (**Addonium** vault, item "Addonium updater signing key"). An **offline
  backup** is kept on separate media.
- Release pipelines receive them as `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, from 1Password at run time for local builds and from
  the protected `release` environment on GitHub Actions for CI (ADR-0011). They never appear in
  the repository or in logs.
- The public key is committed in `tauri.conf.json` and is safe to share.

!!! danger "Losing the private key strands every installed copy"
    Installed apps only accept updates signed with the key they were built with. If the private
    key is lost, existing users can't be updated and have to reinstall by hand. To rotate the key,
    ship one last update signed with the **old** key that contains the **new** public key.

### Producing update artifacts

`bundle.createUpdaterArtifacts` is **off** in `tauri.conf.json`, so everyday builds don't need the
private key. Release builds turn it on with a config override:

```sh
npx tauri build --config '{"bundle":{"createUpdaterArtifacts":true}}'
```

With the signing environment variables set, this produces `Addonium.app.tar.gz` and its `.sig`
alongside the `.dmg`. Both are attached to the GitHub Release; the website then builds the manifest
from them.

## Developer ID signing and notarization

macOS opens Addonium without warnings because every release is **signed** with a Developer ID
certificate and **notarized** by Apple (ADR-0004).

### The certificate

- A **Developer ID Application** certificate of the maintainer's Apple Developer team. Its name,
  `Developer ID Application: <team name> (<Team ID>)`, and the Team ID are public: they're part of
  every signed app.
- Its private key was generated on the maintainer's Mac (Keychain Access → Certificate Assistant →
  Request a Certificate from a Certificate Authority) and lives in the **login keychain**.
- macOS only trusts it alongside Apple's intermediate certificate **Developer ID Certification
  Authority (G2)**, from [Apple's certificate authority page](https://www.apple.com/certificateauthority/).
  Without it, Keychain Access shows the certificate as "not trusted" and
  `security find-identity -v -p codesigning` lists no valid identity. Never mark the certificate
  "Always Trust" by hand.
- Check it with `security find-identity -v -p codesigning`, which should list exactly one
  `Developer ID Application` identity.

### Expiry and renewal

The current certificate expires on **2028-01-15** (see its *Expires* date in Keychain Access).
Apps signed before then keep working after it expires, because their signatures carry a secure
timestamp. New releases need a valid certificate.

1. About a month before expiry, create a new CSR and certificate the same way.
2. Until the old one is removed, two identities share the same name, and `codesign` (and the
   release script) refuse the ambiguous name. Delete the expired one from the login keychain, or
   set `APPLE_SIGNING_IDENTITY` to the new certificate's SHA-1 hash.
3. Update the release workflow's certificate secret (#7) and the expiry date on this page.

### Hardened runtime and notarization

- Tauri signs the app with the **hardened runtime** and no extra entitlements. Add one only when a
  feature needs it, and document why here.
- Notarization uses an **App Store Connect API key** (role: Developer) with `notarytool`. Unlike an
  Apple ID password, it can be revoked on its own.
- `tauri build` notarizes and staples the app. The release process then signs, notarizes and
  staples the `.dmg` too, so a downloaded disk image opens without a Gatekeeper prompt.

## Secrets inventory

By name only. Values never appear in the repository, in logs or in issues.

| Variable | What it is | Local builds (1Password, Addonium vault) | Release workflow (#7) |
|---|---|---|---|
| `APPLE_SIGNING_IDENTITY` | Certificate name (public) | Found in the login keychain | Environment variable |
| `APPLE_TEAM_ID` | Team ID (public) | Read from the identity name | Environment variable |
| `APPLE_API_KEY` | App Store Connect key ID | "Addonium Apple Connect" → `key_id` | `release` environment secret |
| `APPLE_API_ISSUER` | App Store Connect issuer ID | "Addonium Apple Connect" → `issuer_id` | `release` environment secret |
| `APPLE_API_KEY_PATH` | Path to the `.p8` key | "Addonium Apple Connect" → `AuthKey_<key ID>.p8`, written to a private temporary folder | Written from a secret |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` | The certificate and private key as `.p12` | Not needed: the login keychain has them | `release` environment secrets |
| `TAURI_SIGNING_PRIVATE_KEY` | Updater private key | "Addonium updater signing key" → `private key` | `release` environment secret |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password | "Addonium updater signing key" → `password` | `release` environment secret |

## Interim local builds

!!! warning "Temporary"
    Until the release workflow on GitHub Actions exists (#7, ADR-0011), releases are built on the
    maintainer's Mac with `scripts/release-macos-local.sh` (#45). Afterwards this section is
    removed, or kept as a documented fallback.

**Needs:** Xcode (for `notarytool` and `stapler`), the Rust target `aarch64-apple-darwin`, `gh`
signed in, the 1Password CLI `op` signed in to the maintainer's account, `minisign`
(`brew install minisign`), and the Developer ID identity in the login keychain.

**Build:** bump the version in `Cargo.toml` (`[workspace.package]`) on `main`, tag the merged
commit `vX.Y.Z`, check it out cleanly, then run:

```sh
scripts/release-macos-local.sh build
```

The script:

1. Refuses to run unless the tree is clean, `HEAD` is a `vX.Y.Z` tag matching the workspace
   version, the tag is on `origin/main`, and no release for it exists yet.
2. Reads the secrets with `op read`. 1Password asks for approval. The `.p8` goes to a private
   temporary folder, deleted on exit.
3. Builds for Apple Silicon (`tauri build --target aarch64-apple-darwin`) with updater artifacts.
   Tauri signs with the hardened runtime, and notarizes and staples the app.
4. Signs, notarizes and staples the `.dmg`.
5. Verifies the result:
    - `codesign --verify --deep --strict`, the Team ID and the hardened runtime;
    - `spctl` on the app and the `.dmg`;
    - `stapler validate` on both;
    - the same checks on the app inside the updater bundle;
    - the updater `.sig` with `minisign`, against the public key in `tauri.conf.json`.
6. Creates a **draft** GitHub Release with `Addonium_<version>_aarch64.dmg`,
   `Addonium_<version>_aarch64.app.tar.gz` and its `.sig`. Its notes record that it was built
   locally, the commit, the toolchain versions and SHA-256 checksums (provenance).

**Rehearse:** `scripts/release-macos-local.sh rehearse` runs the same build, signing, notarization
and checks on any clean checkout, without the tag checks and without creating a release. The
artifacts stay in `target/aarch64-apple-darwin/release/bundle/`. Use it to test the setup, for
example after renewing the certificate.

**Publish:** review the draft on GitHub, then run:

```sh
scripts/release-macos-local.sh publish vX.Y.Z
```

This publishes the release and runs the website's deploy workflow
(`gh workflow run deploy.yml -R addonium-app/website`). The site then regenerates
`https://addonium.app/updates/latest.json` from the release, and installed copies see the update
(ADR-0008).
