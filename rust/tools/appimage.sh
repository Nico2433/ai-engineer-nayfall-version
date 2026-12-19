#!/usr/bin/env bash
# Builds the Linux AppImage: the desktop app + the console program, the launcher and the icons, in one file.
# Nothing is downloaded: if `appimagetool` isn't installed the AppDir is still generated and the exact command is printed.
#
#   rust/tools/appimage.sh [--out DIR]
#
# env:  SKIP_BUILD=1   use what is already built in rust/target/x86_64-unknown-linux-gnu/release
#       MEMORY_MAX=2G  JOBS=2   (same limits as package.sh)
#       APPIMAGETOOL=  path of appimagetool (default: the one on PATH)
#       APPIMAGE_RUNTIME=  a pinned AppImage runtime file for appimagetool's --runtime-file (CI; default: appimagetool's own download)
#       NO_LIMITS=1    no systemd-run scope / nice (CI)
# Needs for the last step: appimagetool (https://github.com/AppImage/appimagetool, a single binary) and squashfs-tools
# (mksquashfs). The AppImage runtime comes from your appimagetool, it is not fetched here.
# Output in DIR (default rust/dist): AppDir-x86_64/ and, with appimagetool, AI-Engineer-<version>-x86_64.AppImage
#
# Using it: `./AI-Engineer-<version>-x86_64.AppImage` opens the window; `./AI-Engineer-*.AppImage cli <args>` runs the console
# program (e.g. `cli integrate`). On its first start the app writes ~/.local/share/applications/ai-engineer.desktop with
# Exec=<the AppImage file> ($APPIMAGE, not the temporary mount) and the icons, so the KDE/GNOME taskbar shows the icon.
# Updating: not built into an AppImage yet (the app says so); replace the file with the new release's.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RUST="$ROOT/rust"
OUT="$RUST/dist"
while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT="$(mkdir -p "$2" && cd "$2" && pwd)"; shift 2 ;;
    -h|--help) sed -n 2,17p "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
T=x86_64-unknown-linux-gnu
MEMORY_MAX="${MEMORY_MAX:-2G}"; JOBS="${JOBS:-2}"
"$RUST/tools/sync-version.sh" --check || exit 1   # one version for the mod and the app (docs/release.md)
VERSION="$(awk '/^\[workspace.package\]/{p=1;next} p&&/^version *=/{gsub(/[" ]/,"",$3);print $3;exit}' "$RUST/Cargo.toml")"
limited() {
  if [ -n "${NO_LIMITS:-}" ]; then "$@"   # CI runners: no user systemd session, and nothing else shares the machine
  elif command -v systemd-run >/dev/null 2>&1; then
    timeout 3600 systemd-run --user --scope -q -p MemoryMax="$MEMORY_MAX" -p MemorySwapMax=0 nice -n 19 ionice -c3 "$@"
  else timeout 3600 nice -n 19 "$@"; fi
}
if [ -z "${SKIP_BUILD:-}" ]; then
  (cd "$RUST" && limited cargo build --release --locked -j "$JOBS" --target "$T" -p ai-engineer -p ai-engineer-desktop)
fi
BIN="$RUST/target/$T/release"
ASSETS="$RUST/crates/ai-engineer-desktop/assets"
A="$OUT/AppDir-x86_64"
rm -rf "$A"; mkdir -p "$A/usr/bin" "$A/usr/share/applications"
for f in ai-engineer ai-engineer-desktop; do
  [ -f "$BIN/$f" ] || { echo "missing $BIN/$f" >&2; exit 1; }
  install -m 755 "$BIN/$f" "$A/usr/bin/$f"
done
for s in 16 24 32 48 64 128 256; do
  d="$A/usr/share/icons/hicolor/${s}x${s}/apps"; mkdir -p "$d"
  cp "$ASSETS/png/icon-$s.png" "$d/ai-engineer.png"
done
mkdir -p "$A/usr/share/icons/hicolor/scalable/apps"
cp "$ASSETS/icon.svg" "$A/usr/share/icons/hicolor/scalable/apps/ai-engineer.svg"
cp "$ASSETS/png/icon-256.png" "$A/ai-engineer.png"
cp "$ASSETS/png/icon-256.png" "$A/.DirIcon"
cat > "$A/ai-engineer.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=AI Engineer
Comment=Your Factorio AI engineer
Exec=ai-engineer-desktop
Icon=ai-engineer
StartupWMClass=ai-engineer
Categories=Game;Utility;
Terminal=false
DESKTOP
cp "$A/ai-engineer.desktop" "$A/usr/share/applications/"
cat > "$A/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
if [ "${1:-}" = "cli" ]; then shift; exec "$HERE/usr/bin/ai-engineer" "$@"; fi
exec "$HERE/usr/bin/ai-engineer-desktop" "$@"
RUN
chmod 755 "$A/AppRun"
echo "AppDir ready: $A"
TOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
IMG="$OUT/AI-Engineer-$VERSION-x86_64.AppImage"
if [ -n "$TOOL" ]; then
  rm -f "$IMG"
  ARCH=x86_64 "$TOOL" ${APPIMAGE_RUNTIME:+--runtime-file "$APPIMAGE_RUNTIME"} "$A" "$IMG"
  echo "Built $IMG"
  # The app's self-update checks this signature (its trusted comment names the version) with the key built into it.
  rm -f "$IMG.minisig"
  if [ -n "${MINISIGN_KEY:-}" ]; then
    command -v minisign >/dev/null 2>&1 || { echo "MINISIGN_KEY is set but the minisign program isn't installed" >&2; exit 1; }
    minisign -S -s "$MINISIGN_KEY" -m "$IMG" -x "$IMG.minisig" -t "ai-engineer $VERSION appimage-x86_64 min=${MIN_VERSION:-0.2.19}${PRERELEASE:+ pre}"
    echo "signed $IMG (attach both files to the release)"
  else
    echo "NOT SIGNED: set MINISIGN_KEY to your minisign secret key; AppImages don't self-update without $IMG.minisig"
  fi
else
  echo "appimagetool isn't installed, so only the AppDir was made (nothing was downloaded)."
  echo "Install appimagetool (and squashfs-tools), then run:  ARCH=x86_64 appimagetool \"$A\" \"$IMG\""
fi

# Old release build units (crates/xtask/src/prune.rs); a failure here never fails the package.
(cd "$RUST" && cargo xtask prune) || true
