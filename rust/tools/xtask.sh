#!/usr/bin/env bash
# The documented way to run `cargo xtask …`: the build included runs in a scope of 2G of memory, no swap, nice 19 (cargo itself
# with -j 2, from the alias). `cargo xtask` run bare bounds only the harness it starts and the game, not its own compilation.
#   rust/tools/xtask.sh check        rust/tools/xtask.sh test route
# XTASK_NO_LIMITS=1 runs without the scope, on purpose.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -n "${XTASK_NO_LIMITS:-}" ]; then exec cargo xtask "$@"; fi
exec systemd-run --user --scope -q -p MemoryMax=2G -p MemorySwapMax=0 nice -n 19 cargo xtask "$@"
