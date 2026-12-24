#!/usr/bin/env bash
# Signs a DRAFT release made by CI (.github/workflows/release.yml) and publishes it. CI runs this very script in its `sign` job
# (an approval-gated environment holds the key); run it on your own PC as the manual fallback, with the key on your disk. Steps:
#   1. refuse unless the tag is the version in mod/info.json on origin/main, the release exists as a draft and has no .minisig yet;
#   2. download the draft's files into a private temp dir and check them: only the expected ones are there, SHA256SUMS.txt is the one
#      the build made (SUMS_SHA256: the draft can be changed by whoever may write to the repository) and the files match it;
#   3. sign the AppImage and the Windows .exe (minisign asks for the key's password each time),
#      then check the signatures with the public key built into the app (UPDATE_PUBLIC_KEY);
#   4. upload the .minisig files and publish the release (`gh release edit --draft=false`), which (done by your own login) starts .github/workflows/portal.yml.
#
#   MINISIGN_KEY=~/.minisign/ai-engineer-update.key rust/tools/sign-release.sh v0.2.79
#   rust/tools/sign-release.sh --dry-run v0.2.79      download and verify only: no key needed, nothing signed, uploaded or published
#   rust/tools/sign-release.sh --yes v0.2.79          don't ask "publish?" before the last step
#
# env:  MINISIGN_KEY   path of the minisign secret key (required unless --dry-run)
#       MIN_VERSION    oldest installed version allowed to update straight to this one (default 0.2.19, as package.sh)
#       MINISIGN_PASSWORD  the key's password, fed to minisign on stdin (CI; locally leave it unset and minisign asks)
#       NO_FETCH=1     don't `git fetch` (CI checks out the whole history and the tag); origin/main and the tag must be there already
#       PRERELEASE=1   append ` pre` to the AppImage/exe trusted comment (stable installs refuse it)
#       REPO           default Nico2433/ai-engineer-nayfall-version
#       SUMS_SHA256    sha256 of the build's SHA256SUMS.txt. CI passes it from the `release` job and refuses without it; by hand,
#                      without it, the script prints the draft's for you to compare
#       GH             the gh program (default gh)
set -Eeuo pipefail

die() { printf 'sign-release: %s\n' "$*" >&2; exit 1; }
say() { printf '==> %s\n' "$*"; }

DRY=0 YES=0 TAG=""
for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY=1 ;;
    --yes|-y) YES=1 ;;
    -h|--help) sed -n 2,23p "${BASH_SOURCE[0]}"; exit 0 ;;
    -*) die "unknown option $arg" ;;
    *) [[ -z "$TAG" ]] || die "one tag only"; TAG="$arg" ;;
  esac
done
[[ "$TAG" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]] || die "usage: sign-release.sh [--dry-run] [--yes] vX.Y.Z"
VERSION="${BASH_REMATCH[1]}"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
REPO="${REPO:-Nico2433/ai-engineer-nayfall-version}"
MIN_VERSION="${MIN_VERSION:-0.2.19}"
GH="${GH:-gh}"
UPDATER=rust/crates/engineer-core/src/updater.rs
cd "$ROOT"

for tool in "$GH" git sha256sum python3; do command -v "$tool" >/dev/null 2>&1 || die "$tool isn't installed"; done
if (( ! DRY )); then
  command -v minisign >/dev/null 2>&1 || die "minisign isn't installed"
  [[ -n "${MINISIGN_KEY:-}" ]] || die "set MINISIGN_KEY to your minisign secret key (or use --dry-run)"
  [[ -f "$MINISIGN_KEY" ]] || die "MINISIGN_KEY $MINISIGN_KEY isn't a file"
fi

field() { python3 -I -c 'import json,sys; print(json.load(sys.stdin)[sys.argv[1]])' "$1"; }

# --- 1. the tag is what main says, the draft is a draft, nothing is signed yet -------------------------------------------
say "checking $TAG against origin/main"
if [[ -z "${NO_FETCH:-}" ]]; then
  git fetch -q origin main "refs/tags/$TAG:refs/tags/$TAG" || die "can't fetch origin main and tag $TAG (is the tag pushed?)"
fi
main_version="$(git show origin/main:mod/info.json | field version)"
tag_version="$(git show "refs/tags/$TAG:mod/info.json" | field version)"
[[ "$main_version" == "$VERSION" ]] || die "origin/main's mod/info.json is $main_version, not $VERSION"
[[ "$tag_version" == "$VERSION" ]] || die "$TAG's mod/info.json is $tag_version, not $VERSION"

meta="$("$GH" release view "$TAG" -R "$REPO" --json isDraft,isPrerelease,tagName,assets)" \
  || die "no release $TAG in $REPO (did the CI run finish?)"
[[ "$(printf '%s' "$meta" | field tagName)" == "$TAG" ]] || die "the release isn't tagged $TAG"
[[ "$(printf '%s' "$meta" | field isDraft)" == "True" ]] || die "release $TAG is not a draft (already published?)"
printf '%s' "$meta" | python3 -I -c '
import json, sys
names = [a["name"] for a in json.load(sys.stdin)["assets"]]
sigs = [n for n in names if n.endswith(".minisig")]
if sigs:
    sys.exit("the draft already has signatures: " + ", ".join(sigs))
' || die "refusing: signatures already there"

# --- 2. download and verify ------------------------------------------------------------------------------------------------
umask 077
WORK="$(mktemp -d "${TMPDIR:-/tmp}/sign-release.XXXXXXXX")"
trap 'rm -rf "$WORK"' EXIT
say "downloading the draft's files into a private temp dir"
"$GH" release download "$TAG" -R "$REPO" --dir "$WORK"

APPIMAGE="AI-Engineer-$VERSION-x86_64.AppImage"
WINEXE="AI-Engineer-$VERSION-windows.exe"
FILES=(SHA256SUMS.txt "$APPIMAGE" "$WINEXE" "ai-engineer-nayfall_$VERSION.zip")
for f in "${FILES[@]}"; do [[ -f "$WORK/$f" ]] || die "the draft has no $f"; done
for f in "$WORK"/*; do
  [[ " ${FILES[*]} " == *" $(basename "$f") "* ]] || die "the draft has a file that isn't part of a release: $(basename "$f") (docs/release.md)"
done

sums="$(sha256sum "$WORK/SHA256SUMS.txt" | cut -d' ' -f1)"
if [[ -n "${SUMS_SHA256:-}" ]]; then
  [[ "$sums" == "$SUMS_SHA256" ]] \
    || die "the draft's SHA256SUMS.txt ($sums) isn't the one the build made ($SUMS_SHA256): the draft was changed. Nothing was signed."
elif [[ -n "${GITHUB_ACTIONS:-}" ]]; then
  die "no SUMS_SHA256 from the release job: only the draft vouches for its files. Nothing was signed."
else
  say "this draft's SHA256SUMS.txt has the sha256 $sums"
  printf '    Before you type the key password, compare it with the one the build printed: the tag'\''s run of release.yml, job release,\n'
  printf '    step "Release files, SHA256SUMS.txt and notes" (also in the run'\''s summary). Different: stop, the draft was changed.\n'
fi

say "SHA256SUMS.txt"
(cd "$WORK" && sha256sum --strict -c SHA256SUMS.txt)

# The public key the apps were built with (the tag's source): signatures are checked against it, so a wrong secret key is caught
# here and not by every installed app.
PUB="$(git show "refs/tags/$TAG:$UPDATER" | sed -n 's/^pub const UPDATE_PUBLIC_KEY: &str = "\([^"]*\)";.*/\1/p')"
if [[ -z "$PUB" ]]; then
  if (( DRY )); then
    printf 'WARNING: UPDATE_PUBLIC_KEY is empty in %s: apps built from it refuse every update; a real run would stop here.\n' "$TAG" >&2
  else
    die "UPDATE_PUBLIC_KEY is empty in $TAG ($UPDATER): the apps would refuse these signatures. Put the public key in, release again."
  fi
fi

if (( DRY )); then
  say "dry run: would sign and upload"
  printf '  %s.minisig  (ai-engineer %s appimage-x86_64 min=%s%s)\n' "$APPIMAGE" "$VERSION" "$MIN_VERSION" "${PRERELEASE:+ pre}"
  printf '  %s.minisig  (ai-engineer %s windows-x86_64 min=%s%s)\n' "$WINEXE" "$VERSION" "$MIN_VERSION" "${PRERELEASE:+ pre}"
  say "then: gh release edit $TAG --draft=false  (starts the mod portal upload)"
  exit 0
fi

# --- 3. sign (same trusted comments as package.sh / appimage.sh) -----------------------------------------------------------
SIGS=()
sign() { # file comment
  local f="$1" comment="$2"
  say "signing $(basename "$f")"
  if [[ -n "${MINISIGN_PASSWORD:-}" ]]; then   # non-interactive: minisign reads the password from stdin
    printf '%s\n' "$MINISIGN_PASSWORD" | minisign -S -s "$MINISIGN_KEY" -m "$f" -x "$f.minisig" -t "$comment" >/dev/null
  else
    minisign -S -s "$MINISIGN_KEY" -m "$f" -x "$f.minisig" -t "$comment"
  fi
  minisign -V -P "$PUB" -m "$f" -x "$f.minisig" >/dev/null || die "$(basename "$f").minisig doesn't verify with the public key built into the app: wrong secret key?"
  SIGS+=("$f.minisig")
}
sign "$WORK/$APPIMAGE" "ai-engineer $VERSION appimage-x86_64 min=$MIN_VERSION${PRERELEASE:+ pre}"
sign "$WORK/$WINEXE" "ai-engineer $VERSION windows-x86_64 min=$MIN_VERSION${PRERELEASE:+ pre}"

# --- 4. upload and publish -------------------------------------------------------------------------------------------------
say "uploading ${#SIGS[@]} signatures to the draft"
"$GH" release upload "$TAG" -R "$REPO" "${SIGS[@]}"
if (( ! YES )); then
  [[ -t 0 ]] || die "not a terminal: signatures are uploaded; publish with: gh release edit $TAG -R $REPO --draft=false (or rerun with --yes)"
  read -r -p "Publish $TAG now (the app's updater and the mod portal job see it)? [y/N] " ans
  [[ "$ans" == [yY] ]] || die "not published. Publish later with: gh release edit $TAG -R $REPO --draft=false"
fi
"$GH" release edit "$TAG" -R "$REPO" --draft=false
say "$TAG published. A publish by your own login starts the mod portal workflow (portal.yml); CI's sign job calls it itself, since a publish by the CI token starts nothing"
