#!/usr/bin/env bash
# macOS release: the release workflow on GitHub Actions runs it (#7, ADR-0011), and so can the
# maintainer locally (#45).
#
#   scripts/release-macos.sh build      # on a clean checkout of a v* tag on main
#   scripts/release-macos.sh rehearse   # same build and checks, no tag needed, no release
#   scripts/release-macos.sh publish vX.Y.Z
#
# build:    builds for Apple Silicon, signs with the Developer ID Application certificate,
#           notarizes and staples the app and the .dmg, signs the updater bundle, verifies
#           everything, builds the docs site from the same checkout, and creates a DRAFT GitHub
#           Release with the artifacts (the docs as addonium-docs-X.Y.Z.tar.gz, #222).
# rehearse: everything build does except the tag checks and the release, to test the setup.
# publish:  publishes that draft, starts the docs deploy (which publishes that release's docs
#           file) and the website's deploy workflow, so
#           addonium.app/updates/latest.json picks it up (ADR-0008). The release workflow runs
#           it right after build; locally, run it once you've checked the draft.
#
# Secrets: on GitHub Actions they come from the protected `release` environment as environment
# variables, and the certificate is imported into a temporary keychain deleted on exit. Locally
# they come from 1Password (`op read`) and the certificate from the login keychain. Nothing
# secret is written to the repository or printed; the App Store Connect key is written to a
# private temporary folder deleted on exit. Docs: docs/developers/signing.md ("Releases").

set -euo pipefail
set +x # never trace: the environment holds secrets

OP_ACCOUNT="${OP_ACCOUNT:-my.1password.com}"
OP_APPLE="op://Addonium/Addonium Apple Connect"
OP_UPDATER="op://Addonium/Addonium updater signing key"
TARGET="aarch64-apple-darwin" # Apple Silicon only (#50)
# scripts/certs/DeveloperIDG2CA.cer, Apple's Developer ID G2 intermediate (public).
G2_SHA256="F16CD3C54C7F83CEA4BF1A3E6A0819C8AAA8E4A1528FD144715F350643D2DF3A"
IN_CI=false
[[ "${GITHUB_ACTIONS:-}" == true ]] && IN_CI=true

die() {
  printf 'release: %s\n' "$*" >&2
  exit 1
}
step() { printf '\n==> %s\n' "$*"; }

# Runs a GitHub call, trying up to 4 times with a growing pause. api.github.com sometimes drops a
# request, and failing here would waste a signed and notarized build (#197). Only for calls that
# are safe to repeat.
retry() {
  local attempt
  for attempt in 1 2 3 4; do
    "$@" && return 0
    ((attempt < 4)) || break
    printf 'release: GitHub call failed, trying again in %ss\n' $((attempt * 15)) >&2
    sleep $((attempt * 15))
  done
  return 1
}

cd "$(git rev-parse --show-toplevel)"

require_tools() {
  local missing=()
  local tools=(git gh jq npm cargo rustc rustup codesign security spctl xcrun minisign shasum)
  [[ -n "${DOCS_TARBALL:-}" ]] || tools+=(mkdocs)
  [[ "$IN_CI" == true ]] || tools+=(op)
  for tool in "${tools[@]}"; do
    command -v "$tool" >/dev/null || missing+=("$tool")
  done
  xcrun --find notarytool >/dev/null 2>&1 || missing+=("notarytool (Xcode)")
  xcrun --find stapler >/dev/null 2>&1 || missing+=("stapler (Xcode)")
  ((${#missing[@]} == 0)) ||
    die "missing tools: ${missing[*]} (minisign: brew install minisign; mkdocs: pip install -r docs/requirements.txt)"
  grep -qx "$TARGET" <<<"$(rustup target list --installed)" ||
    die "Rust target $TARGET isn't installed (rustup target add $TARGET)"
}

workspace_version() {
  # The app's version is the workspace version (tauri.conf.json has none of its own).
  sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1
}

# --- build ----------------------------------------------------------------------------------

check_checkout() {
  [[ -z "$(git status --porcelain)" ]] || die "the working tree isn't clean"
  if [[ "$MODE" == rehearse ]]; then
    VERSION="$(workspace_version)"
    TAG="v$VERSION (rehearsal)"
    return
  fi
  TAG="$(git describe --exact-match --tags HEAD 2>/dev/null)" || die "HEAD isn't a tag"
  [[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "HEAD's tag $TAG isn't a vX.Y.Z version tag"
  VERSION="${TAG#v}"
  [[ "$(workspace_version)" == "$VERSION" ]] ||
    die "tag $TAG doesn't match the workspace version $(workspace_version) in Cargo.toml"
  git fetch --quiet origin main
  git merge-base --is-ancestor HEAD origin/main || die "$TAG isn't on origin/main"
  if gh release view "$TAG" >/dev/null 2>&1; then
    die "a GitHub Release for $TAG already exists"
  fi
}

ci_keychain() {
  # GitHub Actions: the certificate goes into a temporary keychain, searched first, with the
  # Developer ID G2 intermediate it chains to (scripts/certs, public). Deleted on exit. The
  # certificate variables are unset afterwards, so the Tauri build uses this keychain instead of
  # importing the certificate again.
  : "${APPLE_CERTIFICATE:?missing}" "${APPLE_CERTIFICATE_PASSWORD:?missing}"
  local password p12="$WORK/certificate.p12"
  password="$(openssl rand -hex 24)"
  KEYCHAIN="$WORK/release.keychain-db"
  ORIGINAL_KEYCHAINS="$(security list-keychains -d user | tr -d '"' | xargs)"
  security create-keychain -p "$password" "$KEYCHAIN"
  security set-keychain-settings -lut 21600 "$KEYCHAIN"
  security unlock-keychain -p "$password" "$KEYCHAIN"
  base64 --decode <<<"$APPLE_CERTIFICATE" >"$p12"
  security import "$p12" -k "$KEYCHAIN" -f pkcs12 -P "$APPLE_CERTIFICATE_PASSWORD" \
    -T /usr/bin/codesign >/dev/null
  rm -f "$p12"
  # Exported without its private key (for example from the System keychain, where only the
  # certificate is), it can't sign; say so instead of failing later in the key access list.
  [[ "$(security find-identity -p codesigning "$KEYCHAIN")" =~ [1-9][0-9]*\ identit ]] ||
    die "APPLE_CERTIFICATE has no private key: export the identity (certificate + key) from the login keychain's My Certificates (signing.md)"
  # A .p12 exported from Keychain Access may already include the intermediate; importing it
  # again fails ("already exists"), so only add it when it's missing.
  local present
  present="$(security find-certificate -a -Z -c "Developer ID Certification Authority" \
    "$KEYCHAIN" 2>/dev/null || true)"
  if ! grep -q "SHA-256 hash: $G2_SHA256" <<<"$present"; then
    security import scripts/certs/DeveloperIDG2CA.cer -k "$KEYCHAIN" >/dev/null
  fi
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" \
    "$KEYCHAIN" >/dev/null
  # shellcheck disable=SC2086 # the original list is space-separated paths without spaces
  security list-keychains -d user -s "$KEYCHAIN" $ORIGINAL_KEYCHAINS
  unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD
}

cleanup() {
  if [[ -n "${KEYCHAIN:-}" ]]; then
    # shellcheck disable=SC2086
    security list-keychains -d user -s $ORIGINAL_KEYCHAINS || true
    security delete-keychain "$KEYCHAIN" || true
  fi
  rm -rf "$WORK"
}

signing_identity() {
  # The one Developer ID Application identity (certificate + private key) in the keychain,
  # unless APPLE_SIGNING_IDENTITY names one (it must on GitHub Actions).
  if [[ -z "${APPLE_SIGNING_IDENTITY:-}" ]]; then
    [[ "$IN_CI" == false ]] || die "APPLE_SIGNING_IDENTITY isn't set (release environment variable)"
    local found
    found="$(security find-identity -v -p codesigning |
      sed -n 's/^ *[0-9]*) [0-9A-F]* "\(Developer ID Application: .*\)"$/\1/p')"
    [[ -n "$found" ]] || die "no valid Developer ID Application identity in the keychain"
    [[ "$(printf '%s\n' "$found" | wc -l | tr -d ' ')" == 1 ]] ||
      die "several Developer ID Application identities; set APPLE_SIGNING_IDENTITY to one"
    APPLE_SIGNING_IDENTITY="$found"
  fi
  APPLE_TEAM_ID="${APPLE_SIGNING_IDENTITY##*(}"
  APPLE_TEAM_ID="${APPLE_TEAM_ID%)}"
  [[ "$APPLE_TEAM_ID" =~ ^[A-Z0-9]{10}$ ]] || die "can't read the Team ID from the identity name"
  grep -qF "\"$APPLE_SIGNING_IDENTITY\"" <<<"$(security find-identity -v -p codesigning)" ||
    die "no valid identity \"$APPLE_SIGNING_IDENTITY\" in the keychain (certificate or its chain missing)"
  export APPLE_SIGNING_IDENTITY APPLE_TEAM_ID
}

load_secrets() {
  if [[ "$IN_CI" == true ]]; then
    : "${APPLE_API_KEY:?missing}" "${APPLE_API_ISSUER:?missing}" "${APPLE_API_KEY_P8:?missing}"
    : "${TAURI_SIGNING_PRIVATE_KEY:?missing}" "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:?missing}"
    grep -q "BEGIN PRIVATE KEY" <<<"$APPLE_API_KEY_P8" ||
      die "APPLE_API_KEY_P8 isn't the .p8 file's text (its first line is a BEGIN PRIVATE KEY marker)"
    APPLE_API_KEY_PATH="$WORK/AuthKey_${APPLE_API_KEY}.p8"
    printf '%s\n' "$APPLE_API_KEY_P8" >"$APPLE_API_KEY_PATH"
    chmod 600 "$APPLE_API_KEY_PATH"
    unset APPLE_API_KEY_P8
    export APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH
    export TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
    return
  fi
  # Each `op read` may ask for 1Password approval.
  APPLE_API_KEY="$(op read --account "$OP_ACCOUNT" "$OP_APPLE/key_id")"
  APPLE_API_ISSUER="$(op read --account "$OP_ACCOUNT" "$OP_APPLE/issuer_id")"
  APPLE_API_KEY_PATH="$WORK/AuthKey_${APPLE_API_KEY}.p8"
  op read --account "$OP_ACCOUNT" --out-file "$APPLE_API_KEY_PATH" \
    "$OP_APPLE/AuthKey_${APPLE_API_KEY}.p8" >/dev/null
  chmod 600 "$APPLE_API_KEY_PATH"
  TAURI_SIGNING_PRIVATE_KEY="$(op read --account "$OP_ACCOUNT" "$OP_UPDATER/private key")"
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(op read --account "$OP_ACCOUNT" "$OP_UPDATER/password")"
  export APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH
  export TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
}

notarize() {
  local file="$1" result status
  result="$(xcrun notarytool submit "$file" --key "$APPLE_API_KEY_PATH" \
    --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait --output-format json)"
  status="$(jq -r .status <<<"$result")"
  [[ "$status" == "Accepted" ]] ||
    die "notarization of $(basename "$file") ended as '$status' (id $(jq -r .id <<<"$result")); see: xcrun notarytool log <id> --key … "
}

verify_app() {
  local app="$1" details
  codesign --verify --deep --strict --verbose=2 "$app"
  # Captured first: with pipefail, `codesign | grep -q` fails when grep stops reading early.
  details="$(codesign --display --verbose=4 "$app" 2>&1)"
  grep -q "^TeamIdentifier=$APPLE_TEAM_ID$" <<<"$details" ||
    die "$app isn't signed by team $APPLE_TEAM_ID"
  grep -q "flags=.*runtime" <<<"$details" ||
    die "$app doesn't have the hardened runtime"
  spctl --assess --type execute --verbose=4 "$app"
  xcrun stapler validate "$app"
}

verify_updater_signature() {
  # The .sig must verify against the public key compiled into the app (tauri.conf.json): a
  # bundle installed copies can't verify would strand them (signing.md).
  local bundle="$1"
  jq -r .plugins.updater.pubkey src-tauri/tauri.conf.json | base64 -d >"$WORK/updater.pub"
  base64 -d <"$bundle.sig" >"$WORK/updater.minisig"
  minisign -V -q -p "$WORK/updater.pub" -x "$WORK/updater.minisig" -m "$bundle" ||
    die "the updater signature doesn't verify against the public key in tauri.conf.json"
}

provenance() {
  if [[ "$IN_CI" == true ]]; then
    echo "Built, signed and notarized on **GitHub Actions** by \`scripts/release-macos.sh\`: [workflow run]($GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID)."
  else
    echo "Built, signed and notarized **locally on the maintainer's Mac** with \`scripts/release-macos.sh\`."
  fi
}

release_notes() {
  cat <<EOF
Addonium $VERSION for Apple Silicon Macs (macOS 13 or later).

Download **Addonium_${VERSION}_aarch64.dmg**, open it and drag Addonium to Applications.

### Provenance

$(provenance)

- Commit: \`$(git rev-parse HEAD)\`
- $(rustc --version)
- $(cargo --version)
- Node $(node --version), npm $(npm --version)
- $(npx --no-install tauri --version)
- $(xcodebuild -version | tr '\n' ' ')
- macOS $(sw_vers -productVersion)

### SHA-256

\`\`\`
$(cd "$WORK/assets" && shasum -a 256 -- *)
\`\`\`
EOF
}

# The docs site attached to the release: docs.addonium.app publishes it once the release is out,
# so the user guide matches the app people download and the deploy never runs code from the tag
# (#222). On GitHub Actions a job without secrets builds it (DOCS_TARBALL); locally it's built
# here, before any secret is loaded.
docs_site() {
  if [[ -n "${DOCS_TARBALL:-}" ]]; then
    step "Checking the docs site"
    tar -tzf "$DOCS_TARBALL" | grep -qx './index.html' || die "$DOCS_TARBALL has no index.html"
    cp "$DOCS_TARBALL" "$WORK/docs.tar.gz"
  else
    step "Building the docs"
    mkdocs build --strict --quiet --site-dir "$WORK/site"
    tar -czf "$WORK/docs.tar.gz" -C "$WORK/site" .
  fi
}

build() {
  require_tools
  check_checkout
  WORK="$(mktemp -d)"
  chmod 700 "$WORK"
  trap cleanup EXIT
  mkdir "$WORK/assets"
  docs_site
  [[ "$IN_CI" == false ]] || ci_keychain
  signing_identity

  step "Release $TAG, signed as: $APPLE_SIGNING_IDENTITY"
  load_secrets

  step "Installing dependencies"
  npm ci

  step "Building, signing and notarizing the app (this takes a while)"
  npx --no-install tauri build --target "$TARGET" \
    --config '{"bundle":{"createUpdaterArtifacts":true}}'

  local out="target/$TARGET/release/bundle"
  local app="$out/macos/Addonium.app"
  local bundle="$out/macos/Addonium.app.tar.gz"
  local dmg="$out/dmg/Addonium_${VERSION}_aarch64.dmg"
  for f in "$app" "$bundle" "$bundle.sig" "$dmg"; do
    [[ -e "$f" ]] || die "the build didn't produce $f"
  done

  step "Signing, notarizing and stapling the disk image"
  codesign --force --sign "$APPLE_SIGNING_IDENTITY" --timestamp "$dmg"
  notarize "$dmg"
  xcrun stapler staple "$dmg"

  step "Verifying"
  verify_app "$app"
  spctl --assess --type open --context context:primary-signature --verbose=4 "$dmg"
  xcrun stapler validate "$dmg"
  mkdir "$WORK/unpacked"
  tar -xzf "$bundle" -C "$WORK/unpacked"
  verify_app "$WORK/unpacked/Addonium.app"
  verify_updater_signature "$bundle"

  if [[ "$MODE" == rehearse ]]; then
    step "Rehearsal passed"
    echo "Signed, notarized and verified; no release created. Artifacts: $out"
    return
  fi

  step "Creating the draft GitHub Release"
  cp "$dmg" "$WORK/assets/"
  cp "$bundle" "$WORK/assets/Addonium_${VERSION}_aarch64.app.tar.gz"
  cp "$bundle.sig" "$WORK/assets/Addonium_${VERSION}_aarch64.app.tar.gz.sig"
  cp "$WORK/docs.tar.gz" "$WORK/assets/addonium-docs-${VERSION}.tar.gz"
  release_notes >"$WORK/notes.md"
  # Created empty, then uploaded to, so both steps can be retried: a draft left by a failed
  # attempt is reused, and uploads replace what's there.
  create_draft() {
    gh release view "$TAG" >/dev/null 2>&1 ||
      gh release create "$TAG" --draft --verify-tag --title "Addonium $VERSION" \
        --notes-file "$WORK/notes.md"
  }
  retry create_draft
  [[ "$(retry gh release view "$TAG" --json isDraft --jq .isDraft)" == "true" ]] ||
    die "$TAG exists and isn't a draft"
  retry gh release upload "$TAG" --clobber "$WORK"/assets/*

  step "Done"
  echo "Draft release: $(retry gh release view "$TAG" --json url --jq .url)"
  if [[ -z "${GITHUB_ACTIONS:-}" ]]; then
    echo "Check it, then: scripts/release-macos.sh publish $TAG"
  fi
}

# --- publish --------------------------------------------------------------------------------

publish() {
  local tag="${1:-}"
  [[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: $0 publish vX.Y.Z"
  command -v gh >/dev/null || die "gh is missing"
  [[ "$(retry gh release view "$tag" --json isDraft --jq .isDraft)" == "true" ]] ||
    die "$tag isn't a draft release"
  step "Publishing $tag"
  retry gh release edit "$tag" --draft=false --latest
  step "Publishing the docs of $tag"
  # The user guide follows releases, not main (#222): the deploy publishes the docs file built
  # with this release. The job's own token may start workflows in this repository by dispatch.
  if retry gh workflow run docs.yml -f tag="$tag"; then
    echo "docs.addonium.app is redeploying from $tag."
  else
    echo "Couldn't start the docs deploy. Run: gh workflow run docs.yml -f tag=$tag" >&2
  fi
  step "Redeploying addonium.app"
  # On GitHub Actions a token that may only run the website's workflows; locally, gh's sign-in.
  if (if [[ -n "${WEBSITE_DISPATCH_TOKEN:-}" ]]; then export GH_TOKEN="$WEBSITE_DISPATCH_TOKEN"; fi
    retry gh workflow run deploy.yml -R addonium-app/website); then
    echo "The website is redeploying, so the updater manifest picks the release up."
    echo "Then check: curl -fsS https://addonium.app/updates/latest.json"
  else
    # The release is published either way; the site also rebuilds daily.
    echo "Couldn't start the website's deploy. Run: gh workflow run deploy.yml -R addonium-app/website" >&2
  fi
}

MODE="${1:-}"
case "$MODE" in
build | rehearse) build ;;
publish) publish "${2:-}" ;;
*)
  echo "usage: $0 build | rehearse | publish vX.Y.Z" >&2
  exit 2
  ;;
esac
