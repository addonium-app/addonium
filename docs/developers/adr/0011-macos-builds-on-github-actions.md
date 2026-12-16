# ADR-0011: macOS release builds on GitHub Actions

- **Status:** Accepted
- **Date:** 2026-12-16
- **Supersedes:** the Codemagic parts of ADR-0004 and ADR-0007

## Context
ADR-0004 chose Codemagic (cloud macOS) to build, sign and notarize releases. That was decided
while the project lived on a self-hosted GitLab, which had no macOS runners. ADR-0007 moved the
project to GitHub and kept Codemagic unchanged.

GitHub Actions now offers **Apple Silicon macOS runners** (`macos-15`, `macos-latest`; M1, 3
cores, 7 GB), **free for public repositories** with the standard runner sizes. The images include
Xcode and the tools signing needs (`codesign`, `xcrun notarytool`, `stapler`). The official
`tauri-action` builds, signs, notarizes and publishes Tauri apps to GitHub Releases, which is where
our releases go anyway (ADR-0007).

Keeping Codemagic would mean a second platform, account, dashboard and set of secrets, for work
GitHub can do.

## Decision
1. **macOS release builds run on GitHub Actions**, on the free standard arm64 macOS runner
   (Apple Silicon only, ADR-0006). A `release` workflow builds the `.dmg` and the updater bundles,
   signs them with the Developer ID Application certificate, notarizes and staples them, signs the
   updater bundles with the updater key, and publishes everything as a GitHub Release.
2. **Secrets live in a protected `release` environment**, never in repository-wide secrets:
   - the Developer ID certificate (`.p12`) and its password;
   - the App Store Connect API key for `notarytool`;
   - the updater private key and its password.

   The environment **requires the maintainer's approval** for each run, and only accepts runs from
   version tags on `main` (or a manual dispatch by the maintainer). Workflows triggered by pull
   requests, including from forks, never get these secrets.
3. **Hardening of the release job:** third-party actions are pinned to commit SHAs (as in CI); the
   certificate is imported into a temporary keychain that is deleted at the end of the job; secrets
   are never echoed, and logs are reviewed when the workflow changes.
4. **Publishing triggers the website deploy** (ADR-0008) by a workflow dispatch from the release
   workflow.
5. Interim local builds (#45) remain for testing before the first release, using the same steps
   and the secrets from 1Password.

Unchanged: Developer ID distribution outside the App Store, notarization, the updater keypair and
its custody (ADR-0004); GitHub as the forge and Releases as the host (ADR-0007); the updater
manifest on our own domain (ADR-0008).

## Consequences
- One platform for CI and releases; no Codemagic account or secrets.
- No cost while the repository is public. If it ever became private, macOS minutes would be
  billed (at the macOS rate); revisit then.
- Builds run on a modest machine (3 cores), so a release build takes longer. That's acceptable for
  occasional releases.
- The signing secrets sit with GitHub. The protected environment, approval gate, tag-only trigger
  and no access for pull requests keep their exposure narrow.

## Alternatives considered
- **Keep Codemagic:** works, but duplicates what GitHub provides, with a second set of secrets to
  guard.
- **Larger GitHub macOS runners (`macos-15-xlarge`):** faster, but billed; not needed for
  occasional releases.
- **Self-hosted runner on the maintainer's Mac:** free and fast, but ties releases to one
  machine's availability, and self-hosted runners on public repositories carry risks from
  untrusted pull requests.
- **Local builds only:** fine for testing (#45), but releases should be reproducible in CI, not
  depend on one laptop.
