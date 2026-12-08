#!/usr/bin/env bash
# One version for everything: mod/info.json is the only source (a package.json, while one exists, must agree).
# Sets [workspace.package] version in rust/Cargo.toml and the workspace crates in rust/Cargo.lock, so `ai-engineer cli version`,
# the desktop About, the AppImage / bundle file names and the Windows exe resource all show the mod's version.
#   rust/tools/sync-version.sh           write
#   rust/tools/sync-version.sh --check   exit 1 if anything differs (CI, tests)
set -euo pipefail
RUST="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(dirname "$RUST")"
ver() { sed -n 's/^[[:space:]]*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$1" | head -1; }
V="$(ver "$ROOT/mod/info.json")"
[[ "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "mod/info.json has no x.y.z version" >&2; exit 1; }
[ ! -f "$ROOT/package.json" ] || [ "$(ver "$ROOT/package.json")" = "$V" ] || { echo "package.json version differs from mod/info.json ($V)" >&2; exit 1; }
TOML="$RUST/Cargo.toml"; LOCK="$RUST/Cargo.lock"
fix_toml() { awk -v v="$V" '/^\[workspace.package\]/{p=1} p&&/^version *=/{print "version = \"" v "\"";p=0;next} {print}' "$TOML"; }
fix_lock() { awk -v v="$V" '/^name = "(engineer-core|ai-engineer|ai-engineer-desktop|xtask)"$/{m=1;print;next} m&&/^version = /{print "version = \"" v "\"";m=0;next} {print}' "$LOCK"; }
if [ "${1:-}" = "--check" ]; then
  fix_toml | cmp -s - "$TOML" && fix_lock | cmp -s - "$LOCK" || { echo "rust/ version differs from mod/info.json ($V): run rust/tools/sync-version.sh" >&2; exit 1; }
  echo "versions match: $V"
else
  fix_toml > "$TOML.new" && mv "$TOML.new" "$TOML"
  fix_lock > "$LOCK.new" && mv "$LOCK.new" "$LOCK"
  echo "rust/ version set to $V"
fi
