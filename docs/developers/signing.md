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
