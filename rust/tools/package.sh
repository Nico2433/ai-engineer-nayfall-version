#!/usr/bin/env bash
# Builds the app's programs: for Linux the two that appimage.sh puts in the AppImage, for Windows the ONE program file
# `AI-Engineer-<version>-windows.exe` (the desktop program; `AI-Engineer-<version>-windows.exe cli <args>` is the console, as the
# AppImage's `cli`). Nothing is published and nothing is signed with a key that isn't yours: signing happens only if you point
# MINISIGN_KEY at your own secret key.
#
#   rust/tools/package.sh [--out DIR] [--min-version V] [target ...]
#
# targets (default: both): x86_64-unknown-linux-gnu  x86_64-pc-windows-gnu
# env:  MEMORY_MAX=2G   memory cap of the build (systemd-run, when it exists)
#       JOBS=2          cargo -j
#       MINISIGN_KEY=   path of your minisign secret key: signs the Windows file (needs the `minisign` program)
#       NO_LIMITS=1     build without the systemd-run scope / nice (CI)
#       SKIP_BUILD=1    package what is already built in target/<target>/release (for re-runs)
#
# Output in DIR (default rust/dist): AI-Engineer-<version>-windows.exe (+ .minisig when signed: its trusted comment binds version
# and `min`, like the AppImage's). The Linux programs stay in rust/target/<target>/release.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RUST="$ROOT/rust"
OUT="$RUST/dist"
MIN_VERSION="0.2.19"
TARGETS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT="$(mkdir -p "$2" && cd "$2" && pwd)"; shift 2 ;;
    --min-version) MIN_VERSION="$2"; shift 2 ;;
    -h|--help) sed -n 2,17p "${BASH_SOURCE[0]}"; exit 0 ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) TARGETS+=("$1"); shift ;;
  esac
done
[ ${#TARGETS[@]} -gt 0 ] || TARGETS=(x86_64-unknown-linux-gnu x86_64-pc-windows-gnu)
mkdir -p "$OUT"   # (a fresh tree has no rust/dist: the finished program had nowhere to go)
MEMORY_MAX="${MEMORY_MAX:-2G}"
JOBS="${JOBS:-2}"

"$RUST/tools/sync-version.sh" --check || exit 1   # one version for the mod and the app (docs/release.md)
VERSION="$(awk '/^\[workspace.package\]/{p=1;next} p&&/^version *=/{gsub(/[" ]/,"",$3);print $3;exit}' "$RUST/Cargo.toml")"
[ -n "$VERSION" ] || { echo "can't read the version from rust/Cargo.toml" >&2; exit 1; }

# The same limits the repository asks of every local build: memory-capped, lowest priority, -j JOBS.
limited() {
  if [ -n "${NO_LIMITS:-}" ]; then "$@"   # CI runners: no user systemd session, and nothing else shares the machine
  elif command -v systemd-run >/dev/null 2>&1; then
    timeout 3600 systemd-run --user --scope -q -p MemoryMax="$MEMORY_MAX" -p MemorySwapMax=0 nice -n 19 ionice -c3 "$@"
  else
    timeout 3600 nice -n 19 "$@"
  fi
}

for T in "${TARGETS[@]}"; do
  echo "== $T $VERSION"
  case "$T" in
    x86_64-pc-windows-gnu)
      # One file: the desktop program carries the console (`cli`), the icon and the version resource.
      if [ -z "${SKIP_BUILD:-}" ]; then
        (cd "$RUST" && limited cargo build --release --locked -j "$JOBS" --target "$T" -p ai-engineer-desktop)
      fi
      EXE="$OUT/AI-Engineer-$VERSION-windows.exe"
      [ -f "$RUST/target/$T/release/ai-engineer-desktop.exe" ] || { echo "missing $RUST/target/$T/release/ai-engineer-desktop.exe" >&2; exit 1; }
      cp "$RUST/target/$T/release/ai-engineer-desktop.exe" "$EXE"
      rm -f "$EXE.minisig"   # never a stale signature next to a new file
      if [ -n "${MINISIGN_KEY:-}" ]; then
        command -v minisign >/dev/null 2>&1 || { echo "MINISIGN_KEY is set but the minisign program isn't installed" >&2; exit 1; }
        minisign -S -s "$MINISIGN_KEY" -m "$EXE" -x "$EXE.minisig" -t "ai-engineer $VERSION windows-x86_64 min=$MIN_VERSION${PRERELEASE:+ pre}"
        echo "signed $EXE (attach both files to the release)"
      else
        echo "NOT SIGNED: $EXE has no .minisig (set MINISIGN_KEY to your minisign secret key; the app's own update refuses it)"
      fi
      ;;
    x86_64-unknown-linux-gnu)
      if [ -z "${SKIP_BUILD:-}" ]; then
        (cd "$RUST" && limited cargo build --release --locked -j "$JOBS" --target "$T" -p ai-engineer -p ai-engineer-desktop)
      fi
      ;;
    *) echo "unsupported target $T" >&2; exit 2 ;;
  esac
done

echo
echo "Done (nothing was published):"
ls -1 "$OUT"/AI-Engineer-*-windows.exe* 2>/dev/null || true

# Old release build units (crates/xtask/src/prune.rs); a failure here never fails the package.
(cd "$RUST" && cargo xtask prune) || true
