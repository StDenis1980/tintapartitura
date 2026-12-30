#!/usr/bin/env bash
# Build and package Tinta Partitura for macOS:
#
#   $DIST/tinta-partitura-<version>-macos-<arch>.dmg        Tinta Partitura.app on a drag-to-Applications DMG
#
# Usage: packaging/macos/package.sh [--arch universal|aarch64|x86_64] [--skip-build] [--no-notarize]
#
# Run it on a Mac with the Xcode command line tools (codesign, hdiutil, lipo, plutil) and rustup
# (`rustup target add aarch64-apple-darwin x86_64-apple-darwin` for --arch universal).
#
# Signing (env):
#   MACOS_SIGN_IDENTITY   codesign identity (name or SHA-1). Default "-" = ad-hoc: the app runs on
#                         the Mac that built it, and on other Macs only after the person allows it
#                         (System Settings > Privacy & Security > Open Anyway).
#   MACOS_KEYCHAIN        keychain holding the identity (optional)
#
# Notarization (off unless a Developer ID identity and Apple credentials are both set; the other
# Craft apps take the same variables):
#   APPLE_NOTARY_PROFILE  a notarytool keychain profile (`xcrun notarytool store-credentials`), or
#   APPLE_ID, APPLE_PASSWORD (app-specific password), APPLE_TEAM_ID
# With them the app and the DMG are sent to Apple's notary service, and the ticket is
# stapled to the app and the DMG. --no-notarize skips it even then.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HERE="$ROOT/packaging/macos"
# The Bravura music font is built in from a craft-fonts checkout (apps/tintapartitura/build.rs); its
# licence goes into the bundle.
export CRAFT_FONTS_DIR="$(cd "${CRAFT_FONTS_DIR:-$ROOT/../craft-fonts}" && pwd)"
FONTS="$CRAFT_FONTS_DIR"
APP_TITLE="Tinta Partitura"
SLUG=tinta-partitura
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
DIST="${DIST:-$ROOT/dist/release}"
mkdir -p "$DIST"
DIST="$(cd "$DIST" && pwd)"

ARCH=universal
SKIP_BUILD=0
NO_NOTARIZE=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="${2:-}"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --no-notarize) NO_NOTARIZE=1; shift ;;
    -h | --help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) TARGETS=(aarch64-apple-darwin x86_64-apple-darwin) ;;
  aarch64) TARGETS=(aarch64-apple-darwin) ;;
  x86_64) TARGETS=(x86_64-apple-darwin) ;;
  *) echo "unknown --arch $ARCH" >&2; exit 2 ;;
esac
[[ "$(uname -s)" = Darwin ]] || { echo "error: packaging/macos/package.sh runs on macOS only" >&2; exit 1; }

# The version lives in one place: [workspace.package] version in the root Cargo.toml.
VERSION="${TINTAPARTITURA_VERSION:-$(awk '
  /^\[/ { inpkg = ($0 == "[workspace.package]"); next }
  inpkg && $1 == "version" { v = $3; gsub(/"/, "", v); print v; exit }
' "$ROOT/Cargo.toml")}"
[[ -n "$VERSION" ]] || { echo "error: no [workspace.package] version in Cargo.toml" >&2; exit 1; }
SHORT_VERSION="${VERSION%%-*}"
BUILD_SHA="${TINTAPARTITURA_BUILD_SHA:-$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || echo unknown)}"

# Keep in sync with LSMinimumSystemVersion in Info.plist.in.
export MACOSX_DEPLOYMENT_TARGET=11.0
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
WORK="$CARGO_TARGET_DIR/macos-package"
APP="$WORK/$APP_TITLE.app"
DMG="$DIST/$SLUG-$VERSION-macos-$ARCH.dmg"

# Notarize only what a Developer ID signed, and only with credentials: Tinta Office has no Apple
# Developer account until January 2027, so preview builds stay ad-hoc and skip this.
NOTARIZE=0
NOTARY=()
if [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
  NOTARY=(--keychain-profile "$APPLE_NOTARY_PROFILE")
  [[ -n "${MACOS_KEYCHAIN:-}" ]] && NOTARY+=(--keychain "$MACOS_KEYCHAIN")
elif [[ -n "${APPLE_ID:-}" && -n "${APPLE_PASSWORD:-}" && -n "${APPLE_TEAM_ID:-}" ]]; then
  NOTARY=(--apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID")
fi
if [[ "$NO_NOTARIZE" = 1 ]]; then
  echo "note: --no-notarize: not notarized" >&2
elif [[ "$IDENTITY" = "-" ]]; then
  echo "note: ad-hoc signing (no MACOS_SIGN_IDENTITY): not notarized" >&2
elif [[ ${#NOTARY[@]} = 0 ]]; then
  echo "warning: APPLE_NOTARY_PROFILE, or APPLE_ID + APPLE_PASSWORD + APPLE_TEAM_ID, not set: signed but not notarized" >&2
else
  NOTARIZE=1
fi

echo "==> $APP_TITLE $VERSION for macOS ($ARCH), identity: $IDENTITY, notarize: $NOTARIZE"

# ---- build -------------------------------------------------------------------------------------
if [[ "$SKIP_BUILD" = 0 ]]; then
  args=()
  for t in "${TARGETS[@]}"; do args+=(--target "$t"); done
  (cd "$ROOT" && cargo build --release --locked -p tintapartitura -p tintapartitura-cli "${args[@]}")
fi

rm -rf "$WORK"
mkdir -p "$WORK/bin"
for bin in tintapartitura tintapartitura-cli; do
  inputs=()
  for t in "${TARGETS[@]}"; do inputs+=("$CARGO_TARGET_DIR/$t/release/$bin"); done
  lipo -create -output "$WORK/bin/$bin" "${inputs[@]}"
  lipo -info "$WORK/bin/$bin"
done

sign() {
  # Hardened runtime + secure timestamp for a real identity; ad-hoc can't be timestamped.
  local ts=(--timestamp)
  [[ "$IDENTITY" = "-" ]] && ts=(--timestamp=none)
  local kc=()
  [[ -n "${MACOS_KEYCHAIN:-}" ]] && kc=(--keychain "$MACOS_KEYCHAIN")
  codesign --force --sign "$IDENTITY" ${kc[@]+"${kc[@]}"} "${ts[@]}" "$@"
}

# Send a file to Apple's notary service and wait; on a refusal, print Apple's log and stop.
notarize() {
  local file="$1" out id status
  echo "==> notarizing $(basename "$file") (this can take a few minutes)"
  out="$(xcrun notarytool submit "$file" "${NOTARY[@]}" --wait --timeout 1h --output-format json)" || true
  echo "$out"
  id="$(printf '%s' "$out" | plutil -extract id raw -o - - 2>/dev/null || true)"
  status="$(printf '%s' "$out" | plutil -extract status raw -o - - 2>/dev/null || true)"
  if [[ "$status" != "Accepted" ]]; then
    [[ -n "$id" ]] && { xcrun notarytool log "$id" "${NOTARY[@]}" || true; }
    echo "error: notarization of $(basename "$file") failed (status: ${status:-unknown})" >&2
    exit 1
  fi
}

# Stapling fetches the ticket from Apple, and a dropped connection fails it although notarization
# worked; it is safe to repeat, and a missing ticket still fails every try.
stapler_retry() {
  local attempt
  for attempt in 1 2 3 4; do
    xcrun stapler "$1" "$2" && return 0
    [[ "$attempt" = 4 ]] && break
    echo "warning: stapler $1 failed (attempt $attempt of 4); retrying in $((attempt * 20))s" >&2
    sleep $((attempt * 20))
  done
  echo "error: stapler $1 $(basename "$2") failed 4 times" >&2
  exit 1
}

# ---- the app bundle ----------------------------------------------------------------------------
echo "==> assembling $APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
# Executable and icon carry the display name (CFBundleExecutable / CFBundleIconFile).
cp "$WORK/bin/tintapartitura" "$APP/Contents/MacOS/$APP_TITLE"
# The command line, which AI assistants connect through (docs/mcp.md).
cp "$WORK/bin/tintapartitura-cli" "$APP/Contents/MacOS/tintapartitura-cli"
cp "$ROOT/assets/icons/tinta-partitura.icns" "$APP/Contents/Resources/$APP_TITLE.icns"
# Document icons, named by CFBundleTypeIconFile in Info.plist.in.
cp "$ROOT"/assets/file-icons/*.icns "$APP/Contents/Resources/"
cp "$ROOT/LICENSE-MIT" "$ROOT/LICENSE-APACHE" "$ROOT/NOTICE" "$APP/Contents/Resources/"
cp "$FONTS/fonts/bravura/OFL.txt" "$APP/Contents/Resources/Bravura-OFL.txt"
# Both architectures link the same libraries.
python3 "$ROOT/packaging/third-party.py" "$APP/Contents/Resources/THIRD-PARTY-LICENSES.txt" "${TARGETS[0]}"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/$SHORT_VERSION/g" -e "s/@BUILD_SHA@/$BUILD_SHA/g" \
  "$HERE/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"

# Sign inside-out: the executables, then the bundle (no --deep on the final signature).
sign --options runtime "$APP/Contents/MacOS/tintapartitura-cli"
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP/Contents/MacOS/$APP_TITLE"
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"
if [[ "$NOTARIZE" = 1 ]]; then
  # The app is notarized as a zip and stapled before it goes on the DMG, so it opens offline too.
  ditto -c -k --keepParent "$APP" "$WORK/$SLUG-notarize.zip"
  notarize "$WORK/$SLUG-notarize.zip"
  stapler_retry staple "$APP"
  stapler_retry validate "$APP"
  spctl --assess --type execute -vvv "$APP"
fi

# ---- DMG ---------------------------------------------------------------------------------------
# A plain window (the app and an Applications link); a Tinta background like the other four apps'
# needs a .DS_Store layout written on a Mac, which comes later.
echo "==> building $DMG"
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/$APP_TITLE.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
# `hdiutil create -srcfolder`, not `makehybrid`: makehybrid leaves Finder info on every file, which
# `codesign --verify --strict` then rejects. `create` attaches a device while it copies, which
# fails now and then ("Resource busy"), so it gets a few tries.
hdiutil_retry() {
  local what="$1" attempt
  shift
  for attempt in 1 2 3 4 5; do
    if hdiutil "$@"; then
      return 0
    fi
    [[ "$attempt" = 5 ]] && { echo "hdiutil $what failed 5 times" >&2; return 1; }
    echo "warning: hdiutil $what failed (attempt $attempt of 5); retrying in $((attempt * 10))s" >&2
    sleep $((attempt * 10))
  done
}
hdiutil_retry create create -srcfolder "$STAGE" -volname "$APP_TITLE" -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$DMG"
sign "$DMG"
codesign --verify --strict --verbose=2 "$DMG"
# The app inside the image must still pass --strict.
MOUNT="$WORK/dmg-check"
rm -rf "$MOUNT"
mkdir -p "$MOUNT"
hdiutil_retry attach attach -nobrowse -readonly -mountpoint "$MOUNT" "$DMG" >/dev/null
if ! codesign --verify --strict --deep --verbose=2 "$MOUNT/$APP_TITLE.app"; then
  hdiutil_retry detach detach "$MOUNT" >/dev/null || true
  exit 1
fi
hdiutil_retry detach detach "$MOUNT" >/dev/null
if [[ "$NOTARIZE" = 1 ]]; then
  notarize "$DMG"
  stapler_retry staple "$DMG"
  stapler_retry validate "$DMG"
  spctl --assess --type open --context context:primary-signature -vvv "$DMG"
fi

# No --version: write a tiny score and check that the binary turns it into a PDF.
SMOKE="$WORK/smoke"
mkdir -p "$SMOKE"
cat >"$SMOKE/score.musicxml" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>
XML
"$APP/Contents/MacOS/$APP_TITLE" "$SMOKE/score.musicxml" --pdf "$SMOKE/score.pdf"
head -c 4 "$SMOKE/score.pdf" | grep -q '%PDF' || { echo "error: smoke test: no PDF written" >&2; exit 1; }
echo "smoke test ok: score -> PDF"
echo "==> done"
ls -lh "$DMG"
