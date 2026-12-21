#!/usr/bin/env bash
# Builds the app's files: for Linux a local bundle (folder, tar.gz, manifest), for Windows the ONE program file
# `AI-Engineer-<version>-windows.exe` (the desktop program; `AI-Engineer-<version>-windows.exe cli <args>` is the console, as the
# AppImage's `cli`). Nothing is published and nothing is signed with a key that isn't yours: signing happens only if you point
# MINISIGN_KEY at your own secret key. A release carries only the Windows exe, the AppImage, the mod zip, SHA256SUMS.txt and the two
# .minisig (see release.sh); the bundle, manifests and tar.gz here are local build products.
#
#   rust/tools/package.sh [--out DIR] [--min-version V] [target ...]
#
# targets (default: both): x86_64-unknown-linux-gnu  x86_64-pc-windows-gnu
# env:  MEMORY_MAX=2G   memory cap of the build (systemd-run, when it exists)
#       JOBS=2          cargo -j
#       MINISIGN_KEY=   path of your minisign secret key: signs manifest-<target>.json (needs the `minisign` program)
#       NO_LIMITS=1     build without the systemd-run scope / nice (CI)
#       SKIP_BUILD=1    package what is already built in target/<target>/release (for re-runs)
#
# Output in DIR (default rust/dist):
#   AI-Engineer-<version>-windows.exe (+ .minisig when signed: its trusted comment binds version and `min`, like the AppImage's)
#   (Linux) release/    local only, not attached to the release: manifest-<target>.json (+ .minisig), each file as
#                       <name>-<version>-<target><ext>, SHA256SUMS.txt
#   (Linux) bundle-<target>/    the bundle as an installed folder: console + desktop binaries, README.md, LICENSE, bundle.json
#   (Linux) ai-engineer-<version>-<target>.tar.gz   the same folder (local build product, not published)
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
    -h|--help) sed -n 2,20p "${BASH_SOURCE[0]}"; exit 0 ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) TARGETS+=("$1"); shift ;;
  esac
done
[ ${#TARGETS[@]} -gt 0 ] || TARGETS=(x86_64-unknown-linux-gnu x86_64-pc-windows-gnu)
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

ext_of() { case "$1" in *.exe) echo ".exe" ;; *.md) echo ".md" ;; *) echo "" ;; esac; }
stem_of() { case "$1" in *.exe) echo "${1%.exe}" ;; *.md) echo "${1%.md}" ;; *) echo "$1" ;; esac; }

# A fresh release folder every run, so nothing from an earlier run (an old .minisig, another version's files) can be attached by
# mistake. Build both targets in one run (the default); KEEP_RELEASE=1 keeps what is there when you add one target later.
[ -n "${KEEP_RELEASE:-}" ] || rm -rf "$OUT/release"
mkdir -p "$OUT/release"
for T in "${TARGETS[@]}"; do
  echo "== $T $VERSION"
  case "$T" in
    x86_64-pc-windows-gnu) EXE=".exe" ;;
    x86_64-unknown-linux-gnu) EXE="" ;;
    *) echo "unsupported target $T" >&2; exit 2 ;;
  esac
  if [ "$T" = x86_64-pc-windows-gnu ]; then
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
    continue
  fi
  if [ -z "${SKIP_BUILD:-}" ]; then
    (cd "$RUST" && limited cargo build --release --locked -j "$JOBS" --target "$T" -p ai-engineer -p ai-engineer-desktop)
  fi
  BIN="$RUST/target/$T/release"
  B="$OUT/bundle-$T"
  rm -rf "$B"; mkdir -p "$B"
  for f in "ai-engineer$EXE" "ai-engineer-desktop$EXE"; do
    [ -f "$BIN/$f" ] || { echo "missing $BIN/$f" >&2; exit 1; }
    cp "$BIN/$f" "$B/$f"
  done
  cp "$RUST/tools/BUNDLE-README.md" "$B/README.md"
  cp "$ROOT/LICENSE" "$B/LICENSE"
  # bundle.json: the installed record the updater checks (version, target, SHA-256 of every file).
  {
    printf '{\n  "version": "%s",\n  "target": "%s",\n  "files": {\n' "$VERSION" "$T"
    first=1
    for name in "ai-engineer$EXE" "ai-engineer-desktop$EXE" README.md LICENSE; do
      [ $first -eq 1 ] || printf ',\n'
      first=0
      printf '    "%s": "%s"' "$name" "$(sha256sum "$B/$name" | cut -d' ' -f1)"
    done
    printf '\n  }\n}\n'
  } > "$B/bundle.json"

  # The release's files and the manifest that lists them (name, SHA-256, size, the asset it is downloaded from).
  M="$OUT/release/manifest-$T.json"
  {
    printf '{\n  "schema": 1,\n  "version": "%s",\n  "target": "%s",\n  "min_version": "%s",\n  "files": [\n' "$VERSION" "$T" "$MIN_VERSION"
    first=1
    for name in "ai-engineer$EXE" "ai-engineer-desktop$EXE" README.md LICENSE; do
      asset="$(stem_of "$name")-$VERSION-$T$(ext_of "$name")"
      cp "$B/$name" "$OUT/release/$asset"
      sum="$(sha256sum "$B/$name" | cut -d' ' -f1)"
      size="$(stat -c %s "$B/$name")"
      [ $first -eq 1 ] || printf ',\n'
      first=0
      printf '    {"name": "%s", "sha256": "%s", "size": %s, "asset": "%s"}' "$name" "$sum" "$size" "$asset"
    done
    printf '\n  ]\n}\n'
  } > "$M"
  rm -f "$M.minisig"   # never a stale signature next to a new manifest

  if [ -n "${MINISIGN_KEY:-}" ]; then
    command -v minisign >/dev/null 2>&1 || { echo "MINISIGN_KEY is set but the minisign program isn't installed" >&2; exit 1; }
    minisign -S -s "$MINISIGN_KEY" -m "$M" -x "$M.minisig" -t "ai-engineer $VERSION $T"
    echo "signed $M"
  else
    echo "NOT SIGNED: $M has no .minisig (set MINISIGN_KEY to your minisign secret key; the app refuses unsigned manifests)"
  fi

  # A folder to download by hand.
  ARCHIVE="ai-engineer-$VERSION-$T"
  rm -rf "$OUT/$ARCHIVE" "$OUT/$ARCHIVE".tar.gz "$OUT/$ARCHIVE".zip
  cp -r "$B" "$OUT/$ARCHIVE"
  case "$T" in
    *windows*) (cd "$OUT" && python3 -m zipfile -c "$ARCHIVE.zip" "$ARCHIVE") ;;
    *) (cd "$OUT" && tar czf "$ARCHIVE.tar.gz" "$ARCHIVE") ;;
  esac
  rm -rf "$OUT/$ARCHIVE"
done

(cd "$OUT/release" && sha256sum -- * 2>/dev/null | grep -v SHA256SUMS.txt > SHA256SUMS.txt) || true
echo
echo "Done. Release files in $OUT/release (nothing was published):"
ls -1 "$OUT/release"
ls -1 "$OUT"/AI-Engineer-*-windows.exe* 2>/dev/null || true

# Old release build units (crates/xtask/src/prune.rs); a failure here never fails the package.
(cd "$RUST" && cargo xtask prune) || true
