#!/usr/bin/env bash
# Tinta Partitura: build and check the Flatpak on Vilna OS (or any Linux with flatpak-builder).
#
#   curl -fsSL https://raw.githubusercontent.com/StDenis1980/tintapartitura/claude/project-thread-lfshlw/packaging/linux/vilna-flatpak-test.sh -o ~/vilna-partitura-test.sh
#   bash ~/vilna-partitura-test.sh
#
# What it does:
#   1. clones StDenis1980/tintapartitura (branch $BRANCH), craft-i18n (at craft-i18n.rev) and craft-fonts (main) into
#      ~/tinta-partitura-test/src;
#   2. builds the app inside the Flatpak SDK (freedesktop 25.08 + its Rust extension, with network
#      for the crates), packages it with packaging/linux/package.sh (tar) and installs the tarball
#      into /app exactly as the bundle manifest does, using the same finish-args as the release
#      manifest;
#   3. checks the result inside the build sandbox WITHOUT installing it: a one-bar score is turned
#      into a PDF, desktop entry, metainfo, icons, licences, appstreamcli/desktop-file-validate;
#   4. writes a test bundle ~/tinta-partitura-test/out/partitura-test.flatpak and, with INSTALL=1,
#      installs it per user (a new app id, so nothing of yours is replaced).
# Nothing is pushed or published. Logs: ~/tinta-partitura-test/logs/. Summary at the end and in
# ~/tinta-partitura-test/summary.txt. Time: a cold Rust build is roughly 10-30 minutes; space
# about 8 GB; the first run downloads the SDK (about 1.5 GB).
set -u
BRANCH="${BRANCH:-claude/project-thread-lfshlw}"
WORK="$HOME/tinta-partitura-test"
SRC="$WORK/src"
LOGS="$WORK/logs"
OUT="$WORK/out"
SUMMARY="$WORK/summary.txt"
APP_ID=io.github.stdenis1980.tintapartitura
mkdir -p "$SRC" "$LOGS" "$OUT"
: >"$SUMMARY"
say() { echo "$*" | tee -a "$SUMMARY"; }

if command -v flatpak-builder >/dev/null; then
  FB=(flatpak-builder)
elif [ -x "$HOME/bin/flatpak-builder" ]; then
  FB=("$HOME/bin/flatpak-builder")
elif flatpak info org.flatpak.Builder >/dev/null 2>&1; then
  FB=(flatpak run org.flatpak.Builder)
else
  echo "error: no flatpak-builder (expected ~/bin/flatpak-builder or the org.flatpak.Builder Flatpak)" >&2
  exit 1
fi
say "flatpak-builder: ${FB[*]} ($("${FB[@]}" --version 2>/dev/null))"
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo

app="$SRC/tintapartitura"
if [ ! -d "$app/.git" ]; then
  git clone -q https://github.com/StDenis1980/tintapartitura "$app" || { say "FAIL git clone tintapartitura"; exit 1; }
fi
git -C "$app" fetch -q origin "$BRANCH" && git -C "$app" checkout -q --detach FETCH_HEAD \
  || { say "FAIL git fetch of $BRANCH"; exit 1; }
say "tintapartitura: $(git -C "$app" rev-parse --short HEAD)"
rev="$(tr -d ' \n' <"$app/craft-i18n.rev")"
i18n="$SRC/craft-i18n"
if [ ! -d "$i18n/.git" ]; then
  git clone -q https://github.com/StDenis1980/craft-i18n "$i18n" || { say "FAIL git clone craft-i18n"; exit 1; }
fi
git -C "$i18n" fetch -q origin && git -C "$i18n" checkout -q --detach "$rev" \
  || { say "FAIL craft-i18n checkout $rev"; exit 1; }
say "craft-i18n: $(git -C "$i18n" rev-parse --short HEAD)"
fonts="$SRC/craft-fonts"
if [ ! -d "$fonts/.git" ]; then
  git clone -q https://github.com/StDenis1980/craft-fonts "$fonts" || { say "FAIL git clone craft-fonts"; exit 1; }
fi
git -C "$fonts" fetch -q origin main && git -C "$fonts" checkout -q --detach FETCH_HEAD || { say "FAIL craft-fonts checkout"; exit 1; }
say "craft-fonts: $(git -C "$fonts" rev-parse --short HEAD)"

# The test manifest: build in the SDK, then lay the files out as the release bundle does.
cp "$app/packaging/linux/flatpak/$APP_ID.bundle.yml" "$WORK/release-manifest.yml"
python3 - "$WORK" "$app" "$i18n" "$fonts" <<'PY'
import re, sys
work, app, i18n, fonts = sys.argv[1:5]
text = open(f"{work}/release-manifest.yml", encoding="utf-8").read()
head = text.split("build-options:")[0]  # id, runtime, finish-args: the release's own
manifest = head + f"""sdk-extensions:
  - org.freedesktop.Sdk.Extension.rust-stable
build-options:
  no-debuginfo: true
  append-path: /usr/lib/sdk/rust-stable/bin
  build-args:
    - --share=network
  env:
    CARGO_HOME: /run/build/tintapartitura/cargo-home
    CRAFT_I18N_DIR: /run/build/tintapartitura/craft-i18n-src
    CRAFT_FONTS_DIR: /run/build/tintapartitura/craft-fonts-src
modules:
  - name: tintapartitura
    buildsystem: simple
    build-commands:
      - cargo build --release --locked -p tintapartitura
      - DIST=/run/build/tintapartitura/dist bash packaging/linux/package.sh --skip-build --formats tar
      - mkdir -p /run/build/tintapartitura/stage && tar -xzf dist/tinta-partitura-*-linux-*.tar.gz -C /run/build/tintapartitura/stage --strip-components=1
      - cd /run/build/tintapartitura/stage && install -Dm755 bin/tintapartitura /app/bin/tintapartitura
      - cd /run/build/tintapartitura/stage && install -Dm644 share/applications/@APP@.desktop /app/share/applications/@APP@.desktop
      - cd /run/build/tintapartitura/stage && install -Dm644 share/metainfo/@APP@.metainfo.xml /app/share/metainfo/@APP@.metainfo.xml
      - cd /run/build/tintapartitura/stage && mkdir -p /app/share/icons /app/share/doc && cp -R share/icons/hicolor /app/share/icons/ && cp -R share/doc/tinta-partitura /app/share/doc/
    sources:
      - type: dir
        path: {app}
      - type: dir
        path: {i18n}
        dest: craft-i18n-src
      - type: dir
        path: {fonts}
        dest: craft-fonts-src
""".replace("@APP@", "io.github.stdenis1980.tintapartitura")
open(f"{work}/test-manifest.yml", "w", encoding="utf-8").write(manifest)
PY

start=$(date +%s)
if ! "${FB[@]}" --user --install-deps-from=flathub --force-clean --disable-rofiles-fuse \
    --repo="$WORK/repo" --state-dir="$WORK/state" "$WORK/build" "$WORK/test-manifest.yml" >"$LOGS/build.log" 2>&1; then
  say "FAIL flatpak-builder (see $LOGS/build.log); last lines:"
  tail -30 "$LOGS/build.log" | tee -a "$SUMMARY"
  say "SOME FAILED"; say "Send me $SUMMARY and $LOGS/build.log."; exit 1
fi
say "built in $(( ($(date +%s) - start) / 60 )) min"

# Each check is its own step so the log says which one failed (no set -e).
"${FB[@]}" --run "$WORK/build" "$WORK/test-manifest.yml" sh -c "
    bad=0
    check() { name=\$1; shift; if \"\$@\" >/tmp/check.out 2>&1; then echo \"ok: \$name\"; else echo \"FAILED: \$name\"; cat /tmp/check.out; bad=1; fi; }
    cat >/tmp/score.musicxml <<'XML'
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Piano</part-name></score-part></part-list>
<part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>
XML
    check 'score to PDF' sh -c '/app/bin/tintapartitura /tmp/score.musicxml --pdf /tmp/score.pdf && head -c 4 /tmp/score.pdf | grep -q %PDF'
    check 'StartupWMClass' grep -x 'StartupWMClass=$APP_ID' /app/share/applications/$APP_ID.desktop
    check 'metainfo file' ls /app/share/metainfo/$APP_ID.metainfo.xml
    check 'icons' sh -c 'ls /app/share/icons/hicolor/*/apps/$APP_ID.*'
    check 'licences' ls /app/share/doc/tinta-partitura
    if command -v appstreamcli >/dev/null; then check 'appstreamcli' appstreamcli validate --no-net /app/share/metainfo/$APP_ID.metainfo.xml; fi
    if command -v desktop-file-validate >/dev/null; then check 'desktop-file-validate' desktop-file-validate /app/share/applications/$APP_ID.desktop; fi
    echo \"SMOKE_DONE bad=\$bad\"
    exit \$bad
  " >"$LOGS/smoke.log" 2>&1
run_rc=$?
# The verdict is the checks' own marker; flatpak-builder's exit code is only reported.
if grep -q "^SMOKE_DONE bad=0" "$LOGS/smoke.log"; then
  say "OK smoke checks passed"; grep "^ok:" "$LOGS/smoke.log" | tee -a "$SUMMARY"; fail=0
  [ "$run_rc" = 0 ] || { say "note: flatpak-builder --run exited $run_rc although every check passed; log lines other than the checks:"; grep -v "^ok:\|^SMOKE_DONE" "$LOGS/smoke.log" | tail -15 | tee -a "$SUMMARY"; }
else
  say "FAIL smoke checks (flatpak-builder --run exit $run_rc, see $LOGS/smoke.log)"; tail -20 "$LOGS/smoke.log" | tee -a "$SUMMARY"; grep -A6 "^FAILED:\|^ok:" "$LOGS/smoke.log" | head -60 | tee -a "$SUMMARY"; fail=1
fi

if flatpak build-bundle "$WORK/repo" "$OUT/partitura-test.flatpak" "$APP_ID" master >"$LOGS/bundle.log" 2>&1; then
  say "test bundle: $OUT/partitura-test.flatpak ($(du -h "$OUT/partitura-test.flatpak" | cut -f1))"
  if [ "${INSTALL:-0}" = 1 ]; then
    flatpak install --user -y --noninteractive --reinstall "$OUT/partitura-test.flatpak" >"$LOGS/install.log" 2>&1 \
      && say "installed per user: flatpak run $APP_ID" || { say "WARN install failed (see $LOGS/install.log)"; fail=1; }
  fi
else
  say "WARN no test bundle (see $LOGS/bundle.log)"
fi
say ""
if [ "$fail" = 0 ]; then say "ALL OK"; else say "SOME FAILED"; fi
say "Send me $SUMMARY (and the logs of anything that failed)."
