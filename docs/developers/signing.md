# Signing, notarization and updates

How release builds are trusted: by macOS (Developer ID signing and notarization) and by installed
copies of Addonium (the updater key), and how releases are built: by the release workflow on
GitHub Actions (#7, ADR-0011), or locally as a fallback (#45).

## Updates

### How it works

- Installed copies check **`https://addonium.app/updates/latest.json`** (ADR-0008). The website
  build generates that file from the latest published GitHub Release. The release bundles
  themselves are downloaded from GitHub Releases.
- Every bundle is signed with **our updater key**. The app verifies the signature against the
  **public key compiled into it** (`plugins.updater.pubkey` in `src-tauri/tauri.conf.json`) before
  installing anything. Whoever serves the manifest can't make the app install a bundle we didn't
  sign.
- Checks only happen when the user asks (the status bar, or Settings → General → Software
  update), or at startup, at most once a day, if they turned on automatic checks (#46). Installing always needs a click (spec §9).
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

By name only. Values never appear in the repository, in logs or in issues. On GitHub they live in
the protected `release` environment (Settings → Environments), never as repository secrets.

| Name | What it is | Local builds (1Password, Addonium vault) | Release workflow (`release` environment) |
|---|---|---|---|
| `APPLE_SIGNING_IDENTITY` | Certificate name (public) | Found in the login keychain | Variable |
| `APPLE_TEAM_ID` | Team ID (public) | Read from the identity name | Read from the identity name |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` | The certificate and private key as a base64 `.p12`, and its export password | Not needed: the login keychain has them | Secrets, imported into a temporary keychain |
| `APPLE_API_KEY` | App Store Connect key ID | "Addonium Apple Connect" → `key_id` | Secret |
| `APPLE_API_ISSUER` | App Store Connect issuer ID | "Addonium Apple Connect" → `issuer_id` | Secret |
| `APPLE_API_KEY_P8` | The `.p8` key's text | "Addonium Apple Connect" → `AuthKey_<key ID>.p8` | Secret |
| `APPLE_API_KEY_PATH` | Path to the `.p8` key | Written to a private temporary folder | Written to a private temporary folder |
| `TAURI_SIGNING_PRIVATE_KEY` | Updater private key, as Tauri writes it (base64) | "Addonium updater signing key" → `private key` | Secret |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password | "Addonium updater signing key" → `password` | Secret |
| `WEBSITE_DISPATCH_TOKEN` | Fine-grained token for `addonium-app/website` only, Actions: read and write; it runs the website's deploy workflow | Not needed: `gh` is signed in | Secret. **Expires:** renew it before then (see below) |

The Developer ID certificate's private key was created on the maintainer's Mac. Its `.p12` export
is also kept in 1Password: it's the only copy outside that Mac's keychain.

### Exporting the certificate for the workflow

`APPLE_CERTIFICATE` must hold the **identity**, the certificate together with its private key. A
`.p12` with only the certificate imports fine, but can't sign; the release script stops with
"APPLE_CERTIFICATE has no private key".

The key lives in the **login** keychain, where the signing request was made. Double-clicking the
downloaded `.cer` may have put the certificate in the **System** keychain instead. Exporting from
there gives a `.p12` without the key. So:

1. If the certificate isn't in the login keychain yet, add it there:
   `security import developerID_application.cer -k ~/Library/Keychains/login.keychain-db`.
2. In Keychain Access, select the **login** keychain and **My Certificates**. Expand
   "Developer ID Application: …": a private key must appear under it.
3. Select the certificate row (not the key alone), then **File → Export Items…** as
   **Personal Information Exchange (.p12)** with a strong password.
4. Check it contains a key: `openssl pkcs12 -in Certificates.p12 -info -noout` asks for the
   password and lists a *Shrouded Keybag* when the key is there (add `-legacy` if OpenSSL 3
   reports an unsupported algorithm).
5. Store it: `base64 -i Certificates.p12 | pbcopy`, paste as `APPLE_CERTIFICATE`, set
   `APPLE_CERTIFICATE_PASSWORD`, keep both in 1Password, and delete the exported file.

The Developer ID G2 intermediate certificate, which the signing certificate chains to, is public
and committed as `scripts/certs/DeveloperIDG2CA.cer` (SHA-256
`F1:6C:D3:C5:…:43:D2:DF:3A`, valid until September 2031). The workflow imports it with the
certificate, so the runner doesn't depend on what its image includes.

## Releases

Every release is built by `scripts/release-macos.sh`: on GitHub Actions (normally), or on the
maintainer's Mac (fallback). Both run the same steps and checks.

### Cutting a release

1. Bump the version in `Cargo.toml` (`[workspace.package]`) in a PR and merge it.
2. Tag the merged commit on `main` and push the tag:

    ```sh
    git tag -a vX.Y.Z -m "Addonium X.Y.Z" origin/main
    git push origin vX.Y.Z
    ```

3. The **Release** workflow (`.github/workflows/release.yml`) starts and waits for approval:
   approve it under Actions → the run → **Review deployments**. That's the only approval. It
   builds, signs, notarizes and verifies on an Apple Silicon runner, then publishes the release
   and starts the website's deploy workflow. Most of the time goes to compiling from scratch and
   waiting for Apple's notarization, which can take from minutes to over half an hour.
4. The site regenerates `https://addonium.app/updates/latest.json` from the release, and
   installed copies see the update (ADR-0008). Check it with
   `curl -fsS https://addonium.app/updates/latest.json`.

A failed check stops the job before anything is published. There's no draft to review on this
path: the script's checks are the review.

**Built locally** (the fallback), `scripts/release-macos.sh build` stops at a **draft** release.
Review it (assets, notes, checksums), then run `scripts/release-macos.sh publish vX.Y.Z`, which
publishes it and starts the website's deploy with your `gh` sign-in. Publishing in the GitHub UI
instead doesn't redeploy the site until its daily build; run
`gh workflow run deploy.yml -R addonium-app/website` then.

### What the script does

1. Refuses to run unless the tree is clean, `HEAD` is a `vX.Y.Z` tag matching the workspace
   version, the tag is on `origin/main`, and no release for it exists yet.
2. Gets the secrets: on GitHub Actions from the environment, locally with `op read` (1Password
   asks for approval). The `.p8` goes to a private temporary folder, deleted on exit.
3. On GitHub Actions, imports the certificate and the G2 intermediate into a temporary keychain,
   searched first, and deletes it on exit. Locally, the login keychain is used. Either way the
   identity must be valid (`security find-identity -v`) before anything is built.
4. Builds for Apple Silicon (`tauri build --target aarch64-apple-darwin`) with updater artifacts.
   Tauri signs with the hardened runtime, and notarizes and staples the app.
5. Signs, notarizes and staples the `.dmg`. Its window shows a background with an arrow from the
   app to Applications (`src-tauri/dmg/background.tiff`, made by `npm run brand` from
   `scripts/brand/build.mjs`; the window size and icon positions are `bundle.macOS.dmg` in
   `tauri.conf.json`, #165).
6. Verifies the result:
    - `codesign --verify --deep --strict`, the Team ID and the hardened runtime;
    - `spctl` on the app and the `.dmg`;
    - `stapler validate` on both;
    - the same checks on the app inside the updater bundle;
    - the updater `.sig` with `minisign`, against the public key in `tauri.conf.json`.
7. Takes the docs site of the same commit (`mkdocs build --strict`). On GitHub Actions a separate
   job without secrets builds it, so its Python packages never run next to the signing keys;
   locally it's built before any secret is loaded. Rehearsals do this too.
8. Creates a **draft** GitHub Release with `Addonium_<version>_aarch64.dmg`,
   `Addonium_<version>_aarch64.app.tar.gz` and its `.sig`, and the docs site as
   `addonium-docs-<version>.tar.gz`. On GitHub Actions, the job then signs a provenance
   attestation for the docs file, which the docs deploy requires. Its notes record where it was built
   (with a link to the workflow run on GitHub Actions), the commit, the toolchain versions and
   SHA-256 checksums.
9. On GitHub Actions, the workflow then runs `scripts/release-macos.sh publish vX.Y.Z`: it
   publishes the draft, starts the docs deploy for that tag (`docs.yml`, with the job's own token
   and `actions: write`), which publishes the release's docs file, and starts the website's deploy workflow with `WEBSITE_DISPATCH_TOKEN`.

GitHub calls (creating the draft, uploading, publishing, starting the docs and website deploys)
are tried up to 4 times with a growing pause, so a dropped request doesn't waste a signed and
notarized build.
Each is safe to repeat: a draft left by a failed attempt is reused and uploads replace existing
assets.

Release builds don't use build caches: they compile from scratch, so nothing cached by another
run can end up in a release.

### Rehearsing

`rehearse` runs the same build, signing, notarization and checks without the tag checks and
without creating a release. Use it to test the setup, for example after renewing the certificate
or a secret.

- **On GitHub:** Actions → Release → **Run workflow** on `main`, mode `rehearse`, then approve it.
  This needs `main` among the `release` environment's allowed refs.
- **Locally:** `scripts/release-macos.sh rehearse` on any clean checkout. The artifacts stay in
  `target/aarch64-apple-darwin/release/bundle/`.

### Local fallback

If GitHub Actions is unavailable, run the same script on the maintainer's Mac on a clean checkout
of the tag: `scripts/release-macos.sh build`.

**Needs:** Xcode (for `notarytool` and `stapler`), the Rust target `aarch64-apple-darwin`, `gh`
signed in, the 1Password CLI `op` signed in to the maintainer's account, `minisign`
(`brew install minisign`), MkDocs (`pip install -r docs/requirements.txt`), and the Developer ID identity in the login keychain. The keychain
asks to allow `codesign` to use the key (once per signature, or always if you choose so).

### Renewing secrets

- **Developer ID certificate:** see "Expiry and renewal" above. Export the new certificate and its
  key as a `.p12`, keep it in 1Password, and replace `APPLE_CERTIFICATE`,
  `APPLE_CERTIFICATE_PASSWORD` and the `APPLE_SIGNING_IDENTITY` variable. Rehearse on GitHub.
- **`WEBSITE_DISPATCH_TOKEN`:** before it expires, create a new fine-grained token (resource owner
  `addonium-app`, only `addonium-app/website`, Actions: read and write), replace the secret and
  the 1Password copy. If it expires anyway, publishing still works; redeploy the website by hand
  with `gh workflow run deploy.yml -R addonium-app/website`.
