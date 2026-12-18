#!/usr/bin/env bash
# Publishes the current version (mod/info.json) once it is verified and pushed:
#   1. builds the mod zip, the Linux bundle, the AppImage and the Windows program file (signed when MINISIGN_KEY is set);
#   2. checks that every binary embeds the same mod zip;
#   3. creates the GitHub release v<version> with every file;
#   4. uploads the mod to the Factorio mod portal (publishes it the first time).
#
#   rust/tools/release.sh                 everything
#   rust/tools/release.sh --dry-run       builds and checks, publishes nothing
#   rust/tools/release.sh --no-portal     GitHub only
#   rust/tools/release.sh --no-github     the mod portal only (the build is still done)
#   rust/tools/release.sh --reuse-build   publish what an earlier run (a --dry-run) built for this version and commit
#
# env:  MINISIGN_KEY=~/.minisign/ai-engineer-update.key   sign the update manifests (minisign asks for its password)
#       PORTAL_KEY_FILE=~/.config/factorio-mod-portal.key  the mod portal API key (never printed, never on a command line)
#       REPO=Nico2433/ai-engineer-nayfall-version
set -euo pipefail

DRY=0 GITHUB=1 PORTAL=1 REUSE=0
for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY=1 ;;
    --no-portal) PORTAL=0 ;;
    --no-github) GITHUB=0 ;;
    --reuse-build) REUSE=1 ;;
    -h|--help) sed -n 2,16p "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "unknown option $arg" >&2; exit 2 ;;
  esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
REPO="${REPO:-Nico2433/ai-engineer-nayfall-version}"
PORTAL_KEY_FILE="${PORTAL_KEY_FILE:-$HOME/.config/factorio-mod-portal.key}"
PORTAL_URL="https://mods.factorio.com"
cd "$ROOT"

field() { sed -n "s/^[[:space:]]*\"$1\"[[:space:]]*:[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p" mod/info.json | head -1; }
VERSION="$(field version)"
MOD="$(field name)"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "mod/info.json has no x.y.z version" >&2; exit 1; }
[[ -n "$MOD" ]] || { echo "mod/info.json has no name" >&2; exit 1; }
TAG="v$VERSION"

# --- preconditions -------------------------------------------------------------------------------------------------
rust/tools/sync-version.sh --check
[[ -z "$(git status --porcelain)" ]] || { echo "the working tree has changes: commit them first" >&2; exit 1; }
git fetch -q origin
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || { echo "HEAD isn't origin/main: push first" >&2; exit 1; }
grep -q "^Version: $VERSION$" mod/changelog.txt || { echo "mod/changelog.txt has no entry for $VERSION" >&2; exit 1; }
if (( GITHUB && !DRY )) && gh release view "$TAG" -R "$REPO" >/dev/null 2>&1; then
  echo "release $TAG already exists in $REPO" >&2; exit 1
fi
if (( PORTAL )); then
  [[ -s "$PORTAL_KEY_FILE" ]] || { echo "no mod portal key in $PORTAL_KEY_FILE (or use --no-portal)" >&2; exit 1; }
  [[ "$(stat -c %a "$PORTAL_KEY_FILE")" == "600" ]] || { echo "$PORTAL_KEY_FILE must be mode 600" >&2; exit 1; }
fi

# --- build -----------------------------------------------------------------------------------------------------------
MODZIP="dist/${MOD}_${VERSION}.zip"
if (( REUSE )); then
  [[ "$(cat rust/dist/.built-from 2>/dev/null)" == "$(git rev-parse HEAD)" ]] || { echo "nothing built from HEAD to reuse: run without --reuse-build" >&2; exit 1; }
else
  rm -rf rust/dist dist
  rust/tools/xtask.sh mod package
  [[ -f "$MODZIP" ]] || { echo "$MODZIP wasn't written" >&2; exit 1; }
  nice -n 19 rust/tools/package.sh
  nice -n 19 rust/tools/appimage.sh
  git rev-parse HEAD > rust/dist/.built-from
fi

python3 -I - "$MODZIP" <<'EOF'
import glob, sys
z = open(sys.argv[1], "rb").read()
bins = (glob.glob("rust/dist/AppDir-x86_64/usr/bin/*") + glob.glob("rust/dist/bundle-*/ai-engineer*")
        + glob.glob("rust/dist/AI-Engineer-*-windows.exe"))
bad = [b for b in bins if z not in open(b, "rb").read()]
if not bins or bad:
    sys.exit("these don't embed " + sys.argv[1] + ": " + ", ".join(bad or ["(no binaries found)"]))
print(f"{len(bins)} binaries embed {sys.argv[1]}")
EOF

# What people download: the AppImage (Linux; `cli` runs the console), the Windows program file (`cli` runs the console), the mod
# zip, and their SHA-256 sums. The Linux tar.gz stays a local build product.
ASSETS=(rust/dist/AI-Engineer-"$VERSION"-x86_64.AppImage rust/dist/AI-Engineer-"$VERSION"-windows.exe "$MODZIP")
for a in "${ASSETS[@]}"; do [[ -f "$a" ]] || { echo "missing $a" >&2; exit 1; }; done
SUMS="rust/dist/SHA256SUMS.txt"
for a in "${ASSETS[@]}"; do (cd "$(dirname "$a")" && sha256sum "$(basename "$a")"); done > "$SUMS"
# The updater's files (per-target manifests and the files they name) are only useful signed: an unsigned build's
# updater refuses them, so they're published only with MINISIGN_KEY (rust/dist/release/SHA256SUMS.txt covers them).
if [[ -n "${MINISIGN_KEY:-}" ]]; then
  for f in rust/dist/release/*; do [[ "$(basename "$f")" == SHA256SUMS.txt ]] || ASSETS+=("$f"); done
  # The one-file installs update themselves from these signatures (the trusted comment binds version, file kind and `min`).
  for f in rust/dist/AI-Engineer-"$VERSION"-x86_64.AppImage.minisig rust/dist/AI-Engineer-"$VERSION"-windows.exe.minisig; do
    [[ -f "$f" ]] && ASSETS+=("$f")
  done
  cat rust/dist/release/SHA256SUMS.txt >> "$SUMS"
fi
ASSETS+=("$SUMS")

# The changelog section of this version, as the release notes.
NOTES="$(mktemp)"; trap 'rm -f "$NOTES"' EXIT
awk -v v="$VERSION" '/^Version: /{on=($2==v); next} on && /^-{10,}/{exit} on && !/^Date:|^  Changes:/{sub(/^    - /,"- "); print}' \
  mod/changelog.txt > "$NOTES"
{
  echo
  echo "**Install:** run the AppImage (Linux) or the Windows \`.exe\` (one file; \`<file> cli <args>\` is the console), then install the mod from the app"
  echo "(Settings → Factorio mod, or \`ai-engineer mod install\`). The mod is also on the Factorio mod portal as \`$MOD\`."
  [[ -z "${MINISIGN_KEY:-}" ]] && echo && echo "These files aren't signed: the app's own updater won't install them; download them by hand."
} >> "$NOTES"

if (( DRY )); then
  echo "dry run: built $VERSION, would publish:"; printf '  %s\n' "${ASSETS[@]}"; echo "--- notes"; cat "$NOTES"; exit 0
fi

# --- GitHub ----------------------------------------------------------------------------------------------------------
if (( GITHUB )); then
  git tag -a "$TAG" -m "AI Engineer (Nayfall version) $VERSION"
  git push -q origin "$TAG"
  gh release create "$TAG" -R "$REPO" --title "AI Engineer (Nayfall version) $VERSION" --notes-file "$NOTES" --verify-tag "${ASSETS[@]}"
  echo "GitHub release $TAG published"
fi

# --- Factorio mod portal -----------------------------------------------------------------------------------------------
if (( PORTAL )); then
  HEADERS="$(mktemp)"; chmod 600 "$HEADERS"; trap 'rm -f "$NOTES" "$HEADERS"' EXIT
  printf 'Authorization: Bearer %s\n' "$(tr -d '[:space:]' < "$PORTAL_KEY_FILE")" > "$HEADERS"
  if curl -sf -m 20 "$PORTAL_URL/api/mods/$MOD" >/dev/null; then
    init="$PORTAL_URL/api/v2/mods/releases/init_upload"; first=0
  else
    init="$PORTAL_URL/api/v2/mods/init_publish"; first=1
  fi
  reply="$(curl -s -m 30 -X POST -H @"$HEADERS" -F "mod=$MOD" "$init")"
  url="$(python3 -I -c 'import sys,json; d=json.loads(sys.argv[1]); print(d.get("upload_url") or "")' "$reply")"
  [[ -n "$url" ]] || { echo "mod portal refused: $reply" >&2; exit 1; }
  if (( first )); then
    reply="$(curl -s -m 300 -X POST -F "file=@$MODZIP" -F "description=<PORTAL.md" -F category=utilities \
      -F license=default_mit -F "source_url=https://github.com/$REPO" "$url")"
  else
    reply="$(curl -s -m 300 -X POST -F "file=@$MODZIP" "$url")"
  fi
  python3 -I -c 'import sys,json; d=json.loads(sys.argv[1]); sys.exit(0 if d.get("success") else "mod portal upload failed: " + sys.argv[1])' "$reply"
  echo "mod portal: $MOD $VERSION $( ((first)) && echo published || echo uploaded) ($PORTAL_URL/mod/$MOD)"
fi
