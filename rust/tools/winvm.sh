#!/usr/bin/env bash
# Runs the Windows build of the app and of its tests in the local Windows 11 test VM (isolated, no internet).
#
#   rust/tools/winvm.sh [--out DIR] [--skip-build]
#
# 1. cross-builds (x86_64-pc-windows-gnu, memory-capped, -j JOBS) the Windows program file (package.sh) and the test binaries of
#    engineer-core and ai-engineer (`cargo test --no-run`; the .exe paths come from cargo's JSON output);
# 2. serves them to the guest through the VM's job server as srv/files/aie-* (removed again at the end);
# 3. in the guest (C:\aie-test\ only; the committed tree is mapped to R:
#    so the tests find their fixtures): runs every test exe with --test-threads=1, the program's --version / --help, a `mod install`
#    into a temporary FACTORIO_MODS and `mod status`, resolves the settings folder from %APPDATA% and shows the ACL (icacls) of
#    the credentials.json that the real writer creates (AI_ENGINEER_NO_KEYRING=1, a fake value) and of config.json;
# 4. leaves the full outputs in DIR/results (default: rust/dist/winvm) and stops the job server and the VM only if it started them.
#
# env:  VM_DIR=/run/media/nico/KODAK/fremote-win-vm   the VM's folder (shared with another project: only srv/files/aie-* is touched)
#       VM_QMP=<path>        QMP socket this run adds to the VM (default: a temporary folder)
#       MEMORY_MAX=2G  JOBS=4   build limits (as package.sh)
#       TEST_TIMEOUT=600     seconds one test exe may run in the guest
#       TESTS=<regex>        run only the test binaries whose name matches (e.g. 'switch|runner')
#       TEST_ARGS=<args>     extra arguments for every test exe (a test name filter, --nocapture)
#       SKIP_BUILD=1         same as --skip-build: use what is already built
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RUST="$ROOT/rust"
OUT="$RUST/dist/winvm"
T=x86_64-pc-windows-gnu
VM_DIR="${VM_DIR:-/run/media/nico/KODAK/fremote-win-vm}"
SRV="$VM_DIR/srv"
MEMORY_MAX="${MEMORY_MAX:-2G}"
JOBS="${JOBS:-4}"
TEST_TIMEOUT="${TEST_TIMEOUT:-600}"
SKIP_BUILD="${SKIP_BUILD:-}"
while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT="$(mkdir -p "$2" && cd "$2" && pwd)"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    -h|--help) sed -n 2,21p "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
for f in run-vm.sh wrun.sh qmp.py srv/server.py; do
  [ -e "$VM_DIR/$f" ] || { echo "not a test VM folder: $VM_DIR/$f is missing" >&2; exit 1; }
done
mkdir -p "$OUT/results" "$SRV/files"
WORK="$(mktemp -d)"
STARTED_SERVER="" STARTED_VM="" MADE_DIRS=()

limited() {
  if command -v systemd-run >/dev/null 2>&1; then
    timeout 3600 systemd-run --user --scope -q -p MemoryMax="$MEMORY_MAX" -p MemorySwapMax=0 nice -n 19 ionice -c3 "$@"
  else
    timeout 3600 nice -n 19 "$@"
  fi
}

cleanup() {
  local rc=$?
  set +e
  rm -f "$SRV"/files/aie-* "$SRV"/files/up-aie-*
  if [ -n "$STARTED_VM" ]; then
    echo "== shutting the VM down"
    python3 -I "$VM_DIR/qmp.py" "$QMP" powerdown >/dev/null 2>&1
    for _ in $(seq 120); do pgrep -x qemu-system-x86 >/dev/null || break; sleep 1; done
    if pgrep -x qemu-system-x86 >/dev/null; then echo "the VM did not power down in 120 s; left running" >&2; fi
  fi
  [ -z "$STARTED_SERVER" ] || kill "$STARTED_SERVER" 2>/dev/null
  rm -rf "$WORK"
  for d in "${MADE_DIRS[@]}"; do rmdir "$d" 2>/dev/null; done
  exit "$rc"
}
trap cleanup EXIT

# --- 1. build ---------------------------------------------------------------------------------------------------------------
if [ -z "$SKIP_BUILD" ]; then
  echo "== the Windows program file"
  MEMORY_MAX="$MEMORY_MAX" JOBS="$JOBS" "$RUST/tools/package.sh" --out "$WORK/dist" "$T"
  echo "== test binaries"
  (cd "$RUST" && limited cargo test --no-run --locked -j "$JOBS" --target "$T" -p engineer-core -p ai-engineer -p ai-engineer-desktop \
     --message-format=json > "$WORK/cargo.json")
else
  [ -d "$OUT/last" ] || { echo "--skip-build needs a previous run's $OUT/last" >&2; exit 1; }
  cp -r "$OUT/last/." "$WORK/"
fi
if [ -z "$SKIP_BUILD" ]; then
  python3 -I - "$WORK/cargo.json" "$WORK/tests" "$WORK/tests.list" <<'PY'
import json, os, re, shutil, sys
src, dest, listing = sys.argv[1:4]
os.makedirs(dest, exist_ok=True)
names = []
for line in open(src):
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("reason") != "compiler-artifact" or not m.get("profile", {}).get("test") or not m.get("executable"):
        continue
    crate = os.path.basename(os.path.dirname(m["manifest_path"]))
    stem = re.sub(r"-[0-9a-f]{16}$", "", os.path.splitext(os.path.basename(m["executable"]))[0])
    kind = m["target"]["kind"][0]
    name = f"{crate}-{kind}-{stem}" if kind in ("lib", "bin") else f"{crate}-{stem}"
    shutil.copy(m["executable"], os.path.join(dest, name + ".exe"))
    names.append(name)
    print(f"  {m['executable']} -> {name}.exe")
open(listing, "w").write("\n".join(sorted(names)) + "\n")
# The programs the tests start through CARGO_BIN_EXE_* (a host path): sent under that same path, next to the tree.
import zipfile
with zipfile.ZipFile(os.path.join(os.path.dirname(listing), "aie-bins.zip"), "w", zipfile.ZIP_DEFLATED) as z:
    for line in open(src):
        try: m = json.loads(line)
        except ValueError: continue
        if m.get("reason") == "compiler-artifact" and m.get("executable") and "bin" in m["target"]["kind"] and m["target"]["name"].startswith("aie-") and not m.get("profile", {}).get("test"):
            z.write(m["executable"], m["executable"].lstrip("/"))
PY
  python3 -I - "$WORK/tests" "$WORK/aie-tests.zip" <<'PY'
import os, sys, zipfile
src, out = sys.argv[1:3]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=3) as z:
    for f in sorted(os.listdir(src)): z.write(os.path.join(src, f), f)
PY
  cp "$WORK"/dist/AI-Engineer-*-windows.exe "$WORK/aie-app.exe"
  rm -rf "$OUT/last"; mkdir -p "$OUT/last"
  cp "$WORK/aie-tests.zip" "$WORK/aie-app.exe" "$WORK/aie-bins.zip" "$WORK/tests.list" "$OUT/last/"
fi
# The tests find their fixtures through the build-time CARGO_MANIFEST_DIR (the host's absolute path): the committed tree is sent
# under that same path, and the guest maps it to a drive letter (subst) so "/home/nico/..." resolves there.
git -C "$ROOT" archive --format=zip --prefix="${ROOT#/}/" -o "$WORK/aie-tree.zip" HEAD
cp "$WORK/aie-tests.zip" "$WORK/aie-app.exe" "$WORK/aie-tree.zip" "$WORK/aie-bins.zip" "$SRV/files/"

# --- 2. job server and VM -----------------------------------------------------------------------------------------------------
if ! (exec 3<>/dev/tcp/127.0.0.1/28500) 2>/dev/null; then
  mkdir -p "$SRV/queue" "$SRV/results"
  (cd "$SRV" && exec python3 server.py) >/dev/null 2>&1 &
  STARTED_SERVER=$!
  sleep 1
fi
if pgrep -x qemu-system-x86 >/dev/null; then
  echo "== a qemu is already running: using it"
else
  QMP="${VM_QMP:-$WORK/qmp.sock}"
  # run-vm.sh carries another session's -qmp path; qemu needs that folder to exist.
  own="$(grep -o 'unix:[^, ]*qmp.sock' "$VM_DIR/run-vm.sh" | head -1 | sed 's/^unix://')"
  if [ -n "$own" ] && [ ! -d "$(dirname "$own")" ]; then mkdir -p "$(dirname "$own")"; MADE_DIRS+=("$(dirname "$own")"); fi
  echo "== starting the VM"
  (cd "$VM_DIR" && exec ./run-vm.sh -qmp "unix:$QMP,server,nowait") >"$WORK/vm.log" 2>&1 &
  STARTED_VM=1
fi
echo "== waiting for the guest agent"
sleep 2
for i in $(seq 300); do
  if [ -f "$SRV/last-poll" ] && [ $(( $(date +%s) - $(stat -c %Y "$SRV/last-poll") )) -lt 20 ]; then break; fi
  [ "$i" -lt 300 ] || { echo "the guest agent never polled the job server" >&2; exit 1; }
  sleep 2
done

wrun() { "$VM_DIR/wrun.sh" "$@"; }
res() { tee "$OUT/results/$1.txt"; }

# --- 3. the guest -------------------------------------------------------------------------------------------------------------
echo "== guest: download"
wrun 600 <<'PS' | res 00-setup
$ProgressPreference = 'SilentlyContinue'
$d = 'C:\aie-test'
if (Test-Path $d) { Remove-Item -Recurse -Force $d }
New-Item -ItemType Directory -Force "$d\out" | Out-Null
New-Item -ItemType Directory -Force "$d\app" | Out-Null
Invoke-WebRequest -UseBasicParsing 'http://10.0.2.100/files/aie-app.exe' -OutFile "$d\app\AI-Engineer.exe"
foreach ($n in 'tests', 'tree', 'bins') {
  Invoke-WebRequest -UseBasicParsing "http://10.0.2.100/files/aie-$n.zip" -OutFile "$d\$n.zip"
  Expand-Archive -Force "$d\$n.zip" $(if ($n -eq 'bins') { "$d\tree" } else { "$d\$n" })
}
subst R: /d 2>$null; subst R: "$d\tree"; "R: -> $((subst | Select-String '^R:') )"
Get-ChildItem "$d\tests" | Measure-Object | ForEach-Object { "tests: $($_.Count) exe" }
Get-ChildItem "$d\app" -File | ForEach-Object { "$($_.FullName)  $($_.Length)" }
PS

echo "== guest: bundle"
wrun 300 <<'PS' | res 01-bundle
$ErrorActionPreference = 'Continue'
$b = 'C:\aie-test\app\AI-Engineer.exe'
$mods = 'C:\aie-test\mods'; New-Item -ItemType Directory -Force $mods | Out-Null
$env:FACTORIO_MODS = $mods
$env:AI_ENGINEER_HOME = 'C:\aie-test\home-bundle'
function Run($a) {
  "--- AI-Engineer.exe $a"
  $in = 'C:\aie-test\empty.txt'; '' | Set-Content $in
  $o = 'C:\aie-test\run.out'; $e = 'C:\aie-test\run.err'
  $p = Start-Process $b -ArgumentList $a -RedirectStandardInput $in -RedirectStandardOutput $o -RedirectStandardError $e -PassThru -WindowStyle Hidden
  $null = $p.Handle
  if (-not $p.WaitForExit(30000)) { $p.Kill(); '[killed after 30 s]' }
  (Get-Content $o -Raw); $err = (Get-Content $e -Raw); if ($err) { "[stderr] $err" }
  "[exit $($p.ExitCode)]"
}
Run '--version'; Run '-V'; Run '--help'; Run 'cli --help'; Run 'cli --version'; Run 'cli version'
Run 'cli mod install'; Run 'cli mod status'
"--- $mods"; Get-ChildItem $mods | ForEach-Object { "$($_.Name)  $($_.Length)" }
PS

echo "== guest: the window (a double-click: no console)"
wrun 120 <<'PS' | res 01b-window
$ErrorActionPreference = 'Continue'
$exe = 'C:\aie-test\app\AI-Engineer.exe'
$env:AI_ENGINEER_HOME = 'C:\aie-test\home-window'
$env:AIE_UI_PORT = '28999'
# The PE header says which subsystem: 2 = Windows GUI (no console window), 3 = console.
$bytes = [IO.File]::ReadAllBytes($exe); $pe = [BitConverter]::ToInt32($bytes, 0x3c)
"subsystem: $([BitConverter]::ToUInt16($bytes, $pe + 24 + 68))  (2 = GUI, 3 = console)"
$p = Start-Process $exe -PassThru -RedirectStandardError 'C:\aie-test\window.err' -RedirectStandardOutput 'C:\aie-test\window.out'
$null = $p.Handle
Start-Sleep -Seconds 10
$p.Refresh()
"running after 10 s: $(-not $p.HasExited)   main window handle: $($p.MainWindowHandle)   title: '$($p.MainWindowTitle)'"
if ($p.HasExited) { "exit code: $($p.ExitCode)" }
foreach ($f in 'window.err', 'window.out') { $t = Get-Content "C:\aie-test\$f" -Raw -ErrorAction SilentlyContinue; if ($t) { "[$f] $t" } }
$kids = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($p.Id)" | ForEach-Object { $_.Name })
"child processes: $($kids -join ', ')   (conhost among them: $($kids -contains 'conhost.exe'))"
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; "stopped" }
Remove-Item Env:AIE_UI_PORT
PS

echo "== guest: settings folder and ACLs"
wrun 300 <<'PS' | res 02-config
$ErrorActionPreference = 'Continue'
$b = 'C:\aie-test\app\AI-Engineer.exe'
$probe = 'C:\aie-test\tests\engineer-core-credentials.exe'
"whoami: $(whoami)   real APPDATA: $env:APPDATA   USERPROFILE: $env:USERPROFILE"
# The app's own APPDATA rule, with APPDATA pointed into our folder (the real profile stays untouched).
$env:APPDATA = 'C:\aie-test\appdata'
Remove-Item Env:AI_ENGINEER_HOME -ErrorAction SilentlyContinue
$env:AI_ENGINEER_NO_KEYRING = '1'
function Run($a, $exe = $b, $name = 'AI-Engineer.exe') {
  "--- $name $a"
  $in = 'C:\aie-test\empty.txt'; '' | Set-Content $in
  $o = 'C:\aie-test\run.out'; $e = 'C:\aie-test\run.err'
  $p = Start-Process $exe -ArgumentList $a -RedirectStandardInput $in -RedirectStandardOutput $o -RedirectStandardError $e -PassThru -WindowStyle Hidden
  $null = $p.Handle
  if (-not $p.WaitForExit(30000)) { $p.Kill(); '[killed after 30 s]' }
  (Get-Content $o -Raw); $err = (Get-Content $e -Raw); if ($err) { "[stderr] $err" }
  "[exit $($p.ExitCode)]"
}
Run 'cli logs path'; Run 'cli settings show'; Run 'cli settings humor 2'
"(credentials probe: fake value aie-test-not-a-key)"
Run '--ignored --exact probe_writes_credentials_json_under_ai_engineer_home --nocapture' $probe 'engineer-core-credentials.exe'
function Acls($app) {
  "--- $app"
  Get-ChildItem $app -Recurse -Force -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName)  $($_.Length)" }
  foreach ($p in (Split-Path $app), $app, "$app\credentials.json", "$app\config.json", "$app\logs", "$app\logs\ai-engineer.log") {
    "--- icacls $p"
    if (Test-Path $p) { (icacls $p 2>&1 | Out-String).TrimEnd() } else { '(does not exist)' }
  }
}
Acls (Join-Path $env:APPDATA 'ai-engineer')
# The same under the real profile (what a user's %APPDATA% inherits), in a folder of ours that is removed again.
$real = Join-Path 'C:\Users\tester\AppData\Roaming' 'aie-test-probe\ai-engineer'
$env:AI_ENGINEER_HOME = $real
"=== AI_ENGINEER_HOME=$real"
Run '--ignored --exact probe_writes_credentials_json_under_ai_engineer_home --nocapture' $probe 'engineer-core-credentials.exe'
Run 'cli'
Acls $real
Remove-Item -Recurse -Force (Split-Path $real)
PS

echo "== guest: test binaries"
while read -r name; do
  [ -n "$name" ] || continue
  wrun $((TEST_TIMEOUT + 60)) <<PS | res "10-test-$name"
\$ErrorActionPreference = 'Continue'
\$d = 'C:\\aie-test'; \$name = '$name'
\$env:RUST_BACKTRACE = '0'
\$o = "\$d\\out\\\$name.out"; \$e = "\$d\\out\\\$name.err"
\$p = Start-Process "\$d\\tests\\\$name.exe" -ArgumentList '--test-threads=1 ${TEST_ARGS:-}' -WorkingDirectory 'R:\\' -RedirectStandardOutput \$o -RedirectStandardError \$e -PassThru -WindowStyle Hidden
\$null = \$p.Handle
if (-not \$p.WaitForExit($TEST_TIMEOUT * 1000)) { \$p.Kill(); "TIMEOUT after $TEST_TIMEOUT s" }
\$out = if (Test-Path \$o) { Get-Content \$o } else { @() }
"== \$name exit=\$(\$p.ExitCode)"
\$out | Select-String '^test result|^running ' | ForEach-Object { \$_.Line }
\$i = [array]::IndexOf(\$out, 'failures:')
if (\$i -ge 0) { \$out[\$i..([Math]::Min(\$i + 400, \$out.Count - 1))] }
if (Test-Path \$e) { \$err = Get-Content \$e -TotalCount 20; if (\$err) { '[stderr]'; \$err } }
PS
done < <(grep -E "${TESTS:-.}" "$WORK/tests.list")

echo "== guest: collect full outputs"
wrun 120 <<'PS' >/dev/null
$ProgressPreference = 'SilentlyContinue'
subst R: /d
Compress-Archive -Force 'C:\aie-test\out\*' 'C:\aie-test\out.zip'
Invoke-WebRequest -UseBasicParsing -Method Post -Uri 'http://10.0.2.100/upload?name=aie-out.zip' -InFile 'C:\aie-test\out.zip' | Out-Null
PS
[ -f "$SRV/files/up-aie-out.zip" ] && mv "$SRV/files/up-aie-out.zip" "$OUT/results/full-output.zip"

# --- 4. summary ---------------------------------------------------------------------------------------------------------------
echo
echo "== summary (full text in $OUT/results)"
grep -h '^test result\|^== ' "$OUT"/results/10-test-*.txt || true
