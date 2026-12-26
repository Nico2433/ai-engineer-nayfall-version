#!/usr/bin/env bash
# The notes of a GitHub release, on stdout: what to download, then the version's changelog section. Used by release.yml and release.sh.
#   rust/tools/release-notes.sh [--unsigned]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
field() { sed -n 's/^[[:space:]]*"'"$1"'"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' mod/info.json | head -1; }
MOD="$(field name)"; VERSION="$(field version)"
URL="https://github.com/${REPO:-Nico2433/ai-engineer-nayfall-version}/releases/download/v$VERSION"
link() { printf '[`%s`](%s/%s)' "$1" "$URL" "$1"; }

changes="$(awk -v v="$VERSION" '/^Version: /{on=($2==v); next} on && /^-{10,}/{exit} on && !/^Date:/{if (/^  [^ ].*:$/) {sub(/^  /,"\n### "); sub(/:$/,"\n")} else sub(/^    - /,"- "); print}' mod/changelog.txt)"
[[ -n "$changes" ]] || { echo "empty changelog section for $VERSION" >&2; exit 1; }

cat <<EOF
## What do I download?

- **Windows:** $(link "AI-Engineer-$VERSION-windows.exe")
- **Linux:** $(link "AI-Engineer-$VERSION-x86_64.AppImage")
- **Only the mod** (friends who join your game): $(link "${MOD}_$VERSION.zip")

Open the app and it installs the mod for you (Settings → Factorio mod). The mod is also on the [Factorio mod portal](https://mods.factorio.com/mod/$MOD). You don't need the other files: the app uses the \`.minisig\` ones to check its updates.
EOF
if [[ "${1:-}" == --unsigned ]]; then printf '\n%s\n' "These files aren't signed: the app's own updater won't install them; download them by hand."; fi
printf '\n## What changed\n%s\n' "$changes"
