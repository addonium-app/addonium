#!/usr/bin/env bash
# Interim local macOS release (#45), until the GitHub Actions release workflow (#7, ADR-0011).
#
#   scripts/release-macos-local.sh build      # on a clean checkout of a v* tag on main
#   scripts/release-macos-local.sh rehearse   # same build and checks, no tag needed, no release
#   scripts/release-macos-local.sh publish vX.Y.Z
#
# build:   builds for Apple Silicon, signs with the Developer ID Application certificate in the
#          login keychain, notarizes and staples the app and the .dmg, signs the updater bundle,
#          verifies everything, and creates a DRAFT GitHub Release with the artifacts.
# rehearse: everything build does except the tag checks and the release, to test the setup.
# publish: publishes that draft and redeploys the website, so addonium.app/updates/latest.json
#          picks it up (ADR-0008).
#
# Secrets come from 1Password at run time (`op read`); nothing secret is written to the
# repository or printed. The App Store Connect key is written to a private temporary folder that
# is deleted on exit. The environment variable names match the release workflow (#7), so moving
# to it is a drop-in change. Docs: docs/developers/signing.md ("Interim local builds").

set -euo pipefail
set +x # never trace: the environment holds secrets

OP_ACCOUNT="${OP_ACCOUNT:-my.1password.com}"
OP_APPLE="op://Addonium/Addonium Apple Connect"
OP_UPDATER="op://Addonium/Addonium updater signing key"
TARGET="aarch64-apple-darwin" # Apple Silicon only (#50)
WEBSITE_REPO="addonium-app/website"

die() {
  printf 'release: %s\n' "$*" >&2
  exit 1
}
step() { printf '\n==> %s\n' "$*"; }

cd "$(git rev-parse --show-toplevel)"

require_tools() {
  local missing=()
  for tool in git gh jq op npm cargo rustc rustup codesign spctl xcrun minisign shasum; do
    command -v "$tool" >/dev/null || missing+=("$tool")
  done
  xcrun --find notarytool >/dev/null 2>&1 || missing+=("notarytool (Xcode)")
  xcrun --find stapler >/dev/null 2>&1 || missing+=("stapler (Xcode)")
  ((${#missing[@]} == 0)) || die "missing tools: ${missing[*]} (minisign: brew install minisign)"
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

signing_identity() {
  # The one Developer ID Application identity (certificate + private key) in the keychain,
  # unless APPLE_SIGNING_IDENTITY names one.
  if [[ -z "${APPLE_SIGNING_IDENTITY:-}" ]]; then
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
  export APPLE_SIGNING_IDENTITY APPLE_TEAM_ID
}

load_secrets() {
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

release_notes() {
  cat <<EOF
Addonium $VERSION for Apple Silicon Macs (macOS 13 or later).

Download **Addonium_${VERSION}_aarch64.dmg**, open it and drag Addonium to Applications.

### Provenance

Built, signed and notarized **locally on the maintainer's Mac** with \`scripts/release-macos-local.sh\` (interim process, #45; releases move to GitHub Actions in #7).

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

build() {
  require_tools
  check_checkout
  signing_identity
  WORK="$(mktemp -d)"
  chmod 700 "$WORK"
  trap 'rm -rf "$WORK"' EXIT
  mkdir "$WORK/assets"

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
  release_notes >"$WORK/notes.md"
  gh release create "$TAG" --draft --verify-tag --title "Addonium $VERSION" \
    --notes-file "$WORK/notes.md" "$WORK"/assets/*

  step "Done"
  echo "Draft release: $(gh release view "$TAG" --json url --jq .url)"
  echo "Check it, then publish: scripts/release-macos-local.sh publish $TAG"
}

# --- publish --------------------------------------------------------------------------------

publish() {
  local tag="${1:-}"
  [[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: $0 publish vX.Y.Z"
  command -v gh >/dev/null || die "gh is missing"
  [[ "$(gh release view "$tag" --json isDraft --jq .isDraft)" == "true" ]] ||
    die "$tag isn't a draft release"
  step "Publishing $tag"
  gh release edit "$tag" --draft=false --latest
  step "Redeploying the website, so the updater manifest picks it up (ADR-0008)"
  gh workflow run deploy.yml -R "$WEBSITE_REPO"
  echo "Watch it: gh run watch -R $WEBSITE_REPO \$(gh run list -R $WEBSITE_REPO -w deploy.yml -L 1 --json databaseId --jq '.[0].databaseId')"
  echo "Then check: curl -fsS https://addonium.app/updates/latest.json"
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
