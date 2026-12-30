#!/usr/bin/env bash
# Build and package Tinta Partitura for Linux (x86_64 or aarch64):
#
#   $DIST/tinta-partitura-<version>-linux-<arch>.AppImage  any distro with glibc >= the build's
#   $DIST/tinta-partitura-<version>-linux-<arch>.AppImage.zsync  delta updates (needs zsyncmake)
#   $DIST/tinta-partitura-<version>-linux-<arch>.deb       Debian, Ubuntu, Mint, Pop!_OS, ...
#   $DIST/tinta-partitura-<version>-linux-<arch>.rpm       Fedora, openSUSE, RHEL, ...
#   $DIST/tinta-partitura-<version>-linux-<arch>.tar.gz    plain FHS-style tree (bin/, share/)
#
# Usage: packaging/linux/package.sh [--skip-build] [--formats "appimage deb rpm tar"]
#
# Build on an old distro (Ubuntu 22.04, glibc 2.35) so the binaries run on newer ones, or build
# anywhere with cargo-zigbuild and a glibc floor, then package with --skip-build:
#
#   cargo zigbuild --release --locked -p tintapartitura --target x86_64-unknown-linux-gnu.2.35
#   CROSS_TARGET=x86_64-unknown-linux-gnu packaging/linux/package.sh --skip-build
#
# Needs: cargo; nfpm for deb/rpm (https://nfpm.goreleaser.com); curl for appimagetool, which is
# downloaded (pinned) into $CARGO_TARGET_DIR when it is not on PATH. Optional:
# desktop-file-validate, appstreamcli, zsyncmake (the zsync package) for the AppImage's .zsync.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HERE="$ROOT/packaging/linux"
# The Bravura music font is built in from a craft-fonts checkout (apps/tintapartitura/build.rs); its
# licence is installed with the program.
export CRAFT_FONTS_DIR="$(cd "${CRAFT_FONTS_DIR:-$ROOT/../craft-fonts}" && pwd)"
FONTS="$CRAFT_FONTS_DIR"
APP_ID=io.github.stdenis1980.tintapartitura
SLUG=tinta-partitura
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
DIST="${DIST:-$ROOT/dist/release}"
mkdir -p "$DIST"

SKIP_BUILD=0
FORMATS="appimage deb rpm tar"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --formats) FORMATS="$2"; shift 2 ;;
    -h | --help) sed -n '2,26p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

# The version lives in one place: [workspace.package] version in the root Cargo.toml.
VERSION="${TINTAPARTITURA_VERSION:-$(awk '
  /^\[/ { inpkg = ($0 == "[workspace.package]"); next }
  inpkg && $1 == "version" { v = $3; gsub(/"/, "", v); print v; exit }
' "$ROOT/Cargo.toml")}"
[[ -n "$VERSION" ]] || { echo "error: no [workspace.package] version in Cargo.toml" >&2; exit 1; }
BUILD_DATE="$(date -u +%Y-%m-%d)"

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64) DEB_ARCH=amd64 ;;
  aarch64 | arm64) ARCH=aarch64; DEB_ARCH=arm64 ;;
  *) echo "unsupported architecture $ARCH" >&2; exit 2 ;;
esac
BASENAME="$SLUG-$VERSION-linux-$ARCH"
echo "==> Tinta Partitura $VERSION for Linux $ARCH ($FORMATS)"

if [[ "$SKIP_BUILD" = 0 ]]; then
  (cd "$ROOT" && cargo build --release --locked -p tintapartitura -p tintapartitura-cli ${CROSS_TARGET:+--target "$CROSS_TARGET"})
fi
BIN="$CARGO_TARGET_DIR/${CROSS_TARGET:+$CROSS_TARGET/}release"
WORK="$CARGO_TARGET_DIR/linux-package"
STAGE="$WORK/root"
rm -rf "$WORK"

# ---- stage an FHS tree (shared by every format) -------------------------------------------------
install -Dm755 "$BIN/tintapartitura" "$STAGE/usr/bin/tintapartitura"
strip "$STAGE/usr/bin/tintapartitura" 2>/dev/null || true
# The command line, which AI assistants connect through (docs/mcp.md).
install -Dm755 "$BIN/tintapartitura-cli" "$STAGE/usr/bin/tintapartitura-cli"
strip "$STAGE/usr/bin/tintapartitura-cli" 2>/dev/null || true
install -Dm644 "$HERE/$APP_ID.desktop" "$STAGE/usr/share/applications/$APP_ID.desktop"
mkdir -p "$STAGE/usr/share/metainfo"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@DATE@/$BUILD_DATE/g" \
  "$HERE/$APP_ID.metainfo.xml.in" >"$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
# Translations of both files, keyed by their English (tinta-l10n.txt).
python3 "$HERE/tinta-l10n.py" apply \
  "$STAGE/usr/share/applications/$APP_ID.desktop" "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
mkdir -p "$STAGE/usr/share/icons"
cp -R "$ROOT/assets/icons/hicolor" "$STAGE/usr/share/icons/"
# Document icons for the types the app opens: a hicolor fallback named after each MIME type.
install -d "$STAGE/usr/share/icons/hicolor/scalable/mimetypes"
while read -r ext icon; do
  [[ -z "$ext" || "$ext" == \#* ]] && continue
  install -Dm644 "$ROOT/assets/file-icons/$ext.svg" "$STAGE/usr/share/icons/hicolor/scalable/mimetypes/$icon.svg"
done <"$HERE/mime-icons.txt"
DOC="$STAGE/usr/share/doc/$SLUG"
mkdir -p "$DOC"
cp "$ROOT/LICENSE-MIT" "$ROOT/LICENSE-APACHE" "$ROOT/NOTICE" "$ROOT/README.md" "$DOC/"
install -Dm644 "$FONTS/fonts/bravura/OFL.txt" "$DOC/Bravura-OFL.txt"
python3 "$ROOT/packaging/third-party.py" "$DOC/THIRD-PARTY-LICENSES.txt" "${CROSS_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"

if command -v desktop-file-validate >/dev/null; then
  desktop-file-validate "$STAGE/usr/share/applications/$APP_ID.desktop"
fi
if command -v appstreamcli >/dev/null; then
  appstreamcli validate --no-net --explain "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
fi

has() {
  case " $FORMATS " in *" $1 "*) return 0 ;; *) return 1 ;; esac
}

verify_sha256() {
  printf '%s  %s\n' "$1" "$2" | sha256sum -c -
}

# ---- .tar.gz ------------------------------------------------------------------------------------
if has tar; then
  mkdir -p "$WORK/tar"
  cp -R "$STAGE/usr" "$WORK/tar/$BASENAME"
  tar -C "$WORK/tar" -czf "$DIST/$BASENAME.tar.gz" "$BASENAME"
  echo "wrote $DIST/$BASENAME.tar.gz"
fi

# ---- .deb / .rpm --------------------------------------------------------------------------------
if has deb || has rpm; then
  command -v nfpm >/dev/null || { echo "error: nfpm not found (https://nfpm.goreleaser.com/docs/install/)" >&2; exit 1; }
  export VERSION RELEASE=1 NFPM_ARCH="$DEB_ARCH"
  # nfpm expands env vars in fields like `version` and `arch`, but not in `contents[].src`.
  sed "s|\${STAGE}|$STAGE|g" "$HERE/nfpm.yaml" >"$WORK/nfpm.yaml"
  for fmt in deb rpm; do
    if has "$fmt"; then (cd "$ROOT" && nfpm package -f "$WORK/nfpm.yaml" -p "$fmt" -t "$DIST/$BASENAME.$fmt"); fi
  done
fi

# ---- AppImage -----------------------------------------------------------------------------------
if has appimage; then
  APPIMAGETOOL_VERSION=1.9.1
  APPIMAGE_RUNTIME_VERSION=20251108
  case "$ARCH" in
    x86_64)
      APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
      APPIMAGE_RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
    aarch64)
      APPIMAGETOOL_SHA256=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
      APPIMAGE_RUNTIME_SHA256=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  esac
  APPDIR="$WORK/$SLUG.AppDir"
  cp -R "$STAGE" "$APPDIR"
  ln -s usr/bin/tintapartitura "$APPDIR/AppRun"
  cp "$STAGE/usr/share/applications/$APP_ID.desktop" "$APPDIR/$APP_ID.desktop"
  cp "$STAGE/usr/share/icons/hicolor/256x256/apps/$APP_ID.png" "$APPDIR/$APP_ID.png"
  ln -s "$APP_ID.png" "$APPDIR/.DirIcon"

  TOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
  if [[ -z "$TOOL" ]]; then
    TOOL="$CARGO_TARGET_DIR/appimagetool-$APPIMAGETOOL_VERSION-$ARCH.AppImage"
    if [[ ! -x "$TOOL" ]]; then
      curl --proto '=https' -fsSL -o "$TOOL.download" \
        "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-$ARCH.AppImage"
      verify_sha256 "$APPIMAGETOOL_SHA256" "$TOOL.download"
      chmod 755 "$TOOL.download"
      mv "$TOOL.download" "$TOOL"
    fi
    verify_sha256 "$APPIMAGETOOL_SHA256" "$TOOL"
  fi
  # appimagetool otherwise fetches the unpinned type2-runtime `continuous` build and embeds it.
  RUNTIME="$CARGO_TARGET_DIR/appimage-runtime-$APPIMAGE_RUNTIME_VERSION-$ARCH"
  if [[ ! -f "$RUNTIME" ]]; then
    curl --proto '=https' -fsSL -o "$RUNTIME.download" \
      "https://github.com/AppImage/type2-runtime/releases/download/$APPIMAGE_RUNTIME_VERSION/runtime-$ARCH"
    verify_sha256 "$APPIMAGE_RUNTIME_SHA256" "$RUNTIME.download"
    mv "$RUNTIME.download" "$RUNTIME"
  fi
  verify_sha256 "$APPIMAGE_RUNTIME_SHA256" "$RUNTIME"
  OUT="$(cd "$DIST" && pwd)/$BASENAME.AppImage"
  APPDIR="$(cd "$APPDIR" && pwd)"
  TOOL="$(cd "$(dirname "$TOOL")" && pwd)/$(basename "$TOOL")"
  RUNTIME="$(cd "$(dirname "$RUNTIME")" && pwd)/$(basename "$RUNTIME")"
  # A .zsync left by an earlier run would hide a missing zsyncmake and describe another file.
  rm -f "$OUT.zsync"
  # Update information: AppImageUpdate, AppImageLauncher and the like read it from the file and
  # fetch only the blocks that changed in a newer release, through the .zsync published next to
  # each AppImage on GitHub Releases. `latest` is the newest release that is not a pre-release.
  # A fork's builds point at its own releases through GITHUB_REPOSITORY.
  REPO="${GITHUB_REPOSITORY:-StDenis1980/tintapartitura}"
  UPDATE_INFO="gh-releases-zsync|${REPO%%/*}|${REPO#*/}|latest|$SLUG-*-linux-$ARCH.AppImage.zsync"
  # Extract-and-run: works without FUSE (containers, CI). The output embeds the static runtime,
  # so users don't need libfuse2 either. With zsyncmake on the host appimagetool also writes the
  # .zsync, into its working directory, hence the cd.
  (cd "$DIST" && ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream \
    --runtime-file "$RUNTIME" -u "$UPDATE_INFO" "$APPDIR" "$OUT")
  echo "wrote $OUT"
  if [[ -s "$OUT.zsync" ]]; then
    echo "wrote $OUT.zsync"
  else
    echo "warning: zsyncmake not found, so $OUT.zsync was not written; AppImage delta updates need it" >&2
  fi
fi

if [[ -z "${CROSS_TARGET:-}" || "$CROSS_TARGET" = "$(uname -m)-unknown-linux-gnu" ]]; then
  # No --version: write a tiny score and check that the binary turns it into a PDF.
  SMOKE="$WORK/smoke"
  mkdir -p "$SMOKE"
  cat >"$SMOKE/score.musicxml" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>
XML
  "$STAGE/usr/bin/tintapartitura" "$SMOKE/score.musicxml" --pdf "$SMOKE/score.pdf"
  head -c 4 "$SMOKE/score.pdf" | grep -q '%PDF' || { echo "error: smoke test: no PDF written" >&2; exit 1; }
  echo "smoke test ok: score -> PDF"
fi
echo "==> done"
ls -lh "$DIST"
