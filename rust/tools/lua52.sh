#!/usr/bin/env bash
# Builds the compiler and the interpreter of Lua 5.2 (Factorio's Lua) for `cargo xtask check`, from the official source checked by
# SHA-256, into ~/.cache/aie-lua/5.2.4/ (`luac`, and `lua` for the rows that need no game). Needs cc, curl, tar and sha256sum. Run it once per machine; CI runs it before `check`.
set -euo pipefail
VERSION=5.2.4
SHA256=b9e2e4aad6789b3b63a056d442f7b39f0ecfca3ae0f1fc0ae4e9614401b69f4b # https://www.lua.org/ftp/
OUT="${XDG_CACHE_HOME:-$HOME/.cache}/aie-lua/$VERSION"

if [[ ! -x "$OUT/luac" || ! -x "$OUT/lua" ]]; then
  WORK="$(mktemp -d)"
  trap 'rm -rf -- "$WORK"' EXIT
  curl -fsSL -o "$WORK/lua.tar.gz" "https://www.lua.org/ftp/lua-$VERSION.tar.gz"
  echo "$SHA256  $WORK/lua.tar.gz" | sha256sum -c - >/dev/null || { echo "lua-$VERSION.tar.gz isn't the file whose SHA-256 is pinned here: nothing built" >&2; exit 1; }
  tar -xzf "$WORK/lua.tar.gz" -C "$WORK"
  cd "$WORK/lua-$VERSION/src"
  sources=()
  for f in *.c; do [[ $f == lua.c || $f == luac.c ]] || sources+=("$f"); done
  mkdir -p "$OUT"
  "${CC:-cc}" -O2 -w -o "$OUT/luac.new" luac.c "${sources[@]}" -lm
  "${CC:-cc}" -O2 -w -o "$OUT/lua.new" lua.c "${sources[@]}" -lm
  mv "$OUT/luac.new" "$OUT/luac"
  mv "$OUT/lua.new" "$OUT/lua"
fi
"$OUT/luac" -v
echo "$OUT/luac"
