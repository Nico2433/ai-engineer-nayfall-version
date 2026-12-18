# Releasing the Rust app (packaging, signing, updates)

Status (checked at 0.2.75): **no GitHub release has been published yet**, and step 1 is not done: `UPDATE_PUBLIC_KEY` in `rust/crates/engineer-core/src/updater.rs` is still `""`, so every build refuses every update ("no update key built in"). The README and PORTAL point at the fork's releases page, which stays empty until steps 1-3 are done. The packaging scripts below exist and are exercised by tests (`updater_tests.rs`, `updater_appimage.rs`); the drills of step 5 have not been run for real.

Nothing here publishes anything by itself. The app refuses every update until the owner has done step 1.

## 1. Create the update keys (owner, once)

The app verifies a minisign signature on each release's manifest with a public key built into the binary
(`UPDATE_PUBLIC_KEY` in `rust/crates/engineer-core/src/updater.rs`). In the source it is **empty on purpose**: an app built like
that refuses all updates ("no update key built in").

```sh
minisign -G -p ai-engineer-update.pub -s ~/.minisign/ai-engineer-update.key   # asks for a password: use one
```

- Keep the **secret key** and its password offline/safe (a password manager, not the repository, not CI logs). Whoever has it can
  push an update to every installed app.
- Put the **public key** (the second line of `ai-engineer-update.pub`, the base64 text) into `UPDATE_PUBLIC_KEY`, commit, release.
- Losing the key means no more updates for installed apps (they'd need a manual reinstall with a new key). Rotating the key is the
  same: ship a release signed with the old key that carries the new public key.
- Tests use a throwaway key pair generated in memory; no private key is ever in the repository.

## 2. Build the mod zip and the bundles

```sh
rust/tools/xtask.sh check && rust/tools/xtask.sh mod package        # checks, then dist/ai-engineer-nayfall_<version>.zip (the launcher caps the cold build at 2 GiB; a bare `cargo xtask` does not)
rust/tools/package.sh                       # both targets, into rust/dist (memory-capped, -j 2, lowest priority)
rust/tools/package.sh x86_64-unknown-linux-gnu
MINISIGN_KEY=~/.minisign/ai-engineer-update.key rust/tools/package.sh    # also signs the manifests
MINISIGN_KEY=~/.minisign/ai-engineer-update.key rust/tools/appimage.sh   # the Linux AppImage (see below)
```

Each run starts from a fresh `rust/dist/release/` (set `KEEP_RELEASE=1` to add one target to an earlier run), and `bundle.json` records the SHA-256 of every file (the updater checks the install against it). Per target it writes in `rust/dist/release/`: `manifest-<target>.json` (+ `.minisig` when signed), every file as
`<name>-<version>-<target><ext>` and `SHA256SUMS.txt`; and, next to it, `ai-engineer-<version>-<target>.tar.gz|.zip` for people who
download by hand (console + desktop binaries, README, LICENSE, `bundle.json`).

The manifest lists, for each file: name, SHA-256, size, and the release asset it is downloaded from, plus `version`, `target` and
`min_version` (the oldest installed version that may update straight to this one; older ones are told to download by hand).

## 3. Publish a GitHub release and the mod portal release

`rust/tools/release.sh` does steps 2 and 3 for the version in `mod/info.json`, once it is verified, committed and pushed: it builds the
mod zip, both bundles and the AppImage, checks that every binary embeds the same mod zip, tags `v<version>`, creates the GitHub release
with every file (notes from the changelog), and uploads the mod zip to the Factorio mod portal (publishing `ai-engineer-nayfall` the first
time, with `PORTAL.md` as its description). It stops before building if the versions differ, the tree isn't clean, HEAD isn't
`origin/main`, the changelog has no entry or the release already exists.

```sh
rust/tools/release.sh --dry-run                                        # build and check, publish nothing
rust/tools/release.sh --reuse-build                                    # publish what the dry run built (same commit)
MINISIGN_KEY=~/.minisign/ai-engineer-update.key rust/tools/release.sh  # sign (asks for the key's password) and publish
rust/tools/release.sh --no-portal                                      # GitHub only (or --no-github: the portal only)
```

The portal key is read from `~/.config/factorio-mod-portal.key` (`PORTAL_KEY_FILE`; mode 600, usages *ModPortal: Publish Mods* and
*Upload Mods*). It is never printed or put on a command line. Without `MINISIGN_KEY` the release is unsigned: it downloads and installs
by hand, but the app's updater refuses it.

The release page carries what people download: the AppImage (Linux), the Windows `AI-Engineer-<version>-windows.exe`, the mod zip and `SHA256SUMS.txt` (the Linux tar.gz isn't published). The updater's files (the Linux bundle's manifest, its `.minisig` and the files it names, and the `.minisig` of the AppImage and of the Windows file) are added only when the release is signed, since an unsigned build's updater refuses them.

**Windows is one file** (`ai-engineer-desktop.exe` renamed by `package.sh`): a window program (no console window on a double-click) that is also the console when started as `<file> cli <args>`, the same dispatch as the AppImage's `AppRun` (`ai_engineer::console::run`). `--help`/`-h`/`--version`/`-V` print and exit too. From cmd.exe a window program isn't waited for: `start /wait "" <file> cli <args>` (PowerShell: `Start-Process -Wait -NoNewWindow`) gives the output and the exit code in order. It updates like the AppImage (a signed file beside the running one, `AI-Engineer-<new>-windows.exe`, with the old one left as the way back, then "Restart now"); the signature's trusted comment is `ai-engineer <version> windows-x86_64 min=<x.y.z>` (`package.sh` writes it with `MINISIGN_KEY`). There is no Windows bundle or manifest any more (no release was ever published with one); a Windows *bundle folder* build, as `cargo build` makes, still updates as a bundle when a release carries a Windows manifest, which new releases don't, so it is told to download the `.exe`.

By hand, the rules are:
Create release `v<version>` in `Nico2433/ai-engineer-nayfall-version` and attach **every file of `rust/dist/release/`**: the manifest and its
`.minisig` for each target, and the files it names. Not a draft, not a pre-release (the app ignores those). The app only trusts
asset URLs under `https://github.com/Nico2433/ai-engineer-nayfall-version/releases/download/`.

## 4. What the app does with it

`ai-engineer update check|apply|rollback|status|policy` and Settings > App & updates:

1. read GitHub's latest release (read-only), download `manifest-<target>.json` and its `.minisig`;
2. verify the signature with the built-in key, then the target, the version (**never a downgrade or the same one**), `min_version`;
3. download each listed file (HTTPS, GitHub hosts only, size capped), check size and SHA-256, stage in
   `<config folder>/updates/staging/<version>`;
4. when the app has exited, the **staged** copy (not the running one) runs in updater mode, re-checks signature and checksums, copies
   the current bundle to `updates/previous`, and replaces the files one by one (each through a temporary name and a rename); the
   marker `bundle.json` moves last. An interrupted switch leaves launchable programs, and the next look (`update status`, or the next
   switch) puts the previous version back whole;
5. `update rollback` puts `previous` back the same way.

Policy: `auto` downloads and checks in the background (installs when the app is quit), `notify` only tells, `off` looks at nothing.

**Disabled** (with the reason said): installs managed by a package manager or an installer (system folders such as `/usr`, `/opt`,
`/nix/store`, `Program Files`), builds that aren't a bundle (no `bundle.json` next to the binary, e.g. `cargo run`), and folders the
user can't write.

## 5. Drills before the first real release

- Build, sign with a **test** key, put that test public key into a local build, serve a fake release and update from an older bundle
  (the automated tests do this in memory; do it once with real files too).
- Windows without a Windows machine: `rust/tools/winvm.sh` cross-builds the Windows program file and the test binaries of `engineer-core`, `ai-engineer` and `ai-engineer-desktop`
  and runs them in the local Windows 11 test VM (`/run/media/nico/KODAK/fremote-win-vm`, no internet; set `VM_DIR` for another one).
  It serves them as `srv/files/aie-*` through that VM's job server, runs every test exe with `--test-threads=1`, the program's `--version`/`--help`/`cli version`/`cli mod install`/`cli mod status`, a start with no console (a window process that stays up, its subsystem, no `conhost` child), the, the `%APPDATA%` settings-folder resolution and the ACL (`icacls`) of the
  `credentials.json` the real writer creates (fake value, `AI_ENGINEER_NO_KEYRING=1`). Everything in the guest stays under
  `C:\aie-test\`; outputs go to `rust/dist/winvm/results/`; it starts the job server and VM only if they aren't running and stops what
  it started. Nothing else may be running the VM at the same time.
- Windows: run `AI-Engineer-<version>-windows.exe` from a folder under your user (not `Program Files`), update from Settings > App & updates
  (the new file appears beside it; "Restart now"), and go back by starting the old file. `winvm.sh` covers everything but the signed update itself.

## 6. Security properties of the updater (and how to rotate the key)

- **Who runs the switch:** a *helper*: a copy of the **installed** release's own `ai-engineer`, hash-checked against `bundle.json`,
  run from the private update folder. Never an executable that came with the update. It only starts from that folder, only after the
  app's process has exited **and** no copy of the app answers on its port (otherwise it does nothing), and it verifies with the
  public key built into the installed release.
- **Nothing in `pending.json`/`journal.json` is trusted:** the action is a fixed set, the version must be exactly `x.y.z`, and each
  file is bound to one install folder, platform and installed version; what it points at is verified again (signature, then every
  file hashed *while it is copied* into place).
- **Where it writes:** the update folder is private to the user; the install folder must be yours and not writable by group/others
  (`ai-engineer update secure` makes it so; on Windows it applies the owner-only ACL); links are refused; temporary files are created
  exclusively; backup, journal and files are flushed before they are relied on; one transaction at a time (a lock file).
- **Backup and recovery:** `update/previous` is a verified inventory (hashes) of the bundle that was installed; it is checked again
  before any restore. An interrupted switch leaves launchable programs; `ai-engineer update status` only *reports* it (read-only) and
  `ai-engineer update repair` (app stopped) or the next switch restores the previous version. A damaged or missing backup never clears
  the journal.
- **Key rotation:** a release is verified by the key of the *installed* release. To rotate: build release **N** with the **new**
  public key in `UPDATE_PUBLIC_KEY` but **sign its manifest with the old key**; installs of N-1 verify it with the old key and become
  N, which carries the new key; release N+1 is signed with the new key. Keep the old key until N is the oldest version in use you
  care about.

### Round 2 of the review (what changed)

- **Windows ACL:** a folder counts as private only if its owner is the current user, its DACL is protected, and it has exactly one
  entry: an *allow* with full control for the current user's SID (the ACL is now written with that SID, not "Owner Rights").
  Compiled for Windows but only run there by the owner (see step 5).
- **Helper path:** `verify()` also requires the settings folder and every folder above it to be the user's (or root's) and not
  writable by group/others (sticky root-owned like `/tmp` is fine), as for the install folder, and the helper is hashed again right
  before it is started. (On Windows the profile folders are the user's by default; the folders the updater makes carry the ACL above.)
- **Lock:** an exclusive lock held by the operating system (flock / LockFileEx) on `lock` for the whole transaction. It goes when the
  process does, however it ends; no stale-lock guessing.
- **Identity:** everything the updater keeps for an install (backup, pending, journal, helper, staging) is under
  `updates/<id>` where `id` = hash of the canonical install folder + target; `pending`, `journal` and the backup carry it and it is
  checked before rollback, repair and restore.
- **`update secure`:** refuses system/package-managed folders and folders without a valid `bundle.json` *before* changing any
  permission.
- **`update repair`:** done by a helper taken from the verified backup (not the install, which may be half replaced; not the bundle at
  all), started when the console command ends, through the same path as a switch, so it works on Windows too.

### Round 3 (the whole chain)

- Every path the updater trusts (the install folder, the settings folder, the helper's) must be absolute and canonical (no link, no
  `..`); a relative `AI_ENGINEER_HOME` is resolved to its absolute path first, and when it can't be resolved self-update is refused.
- **Unix:** every folder from the path up to `/` must be the user's or root's and not group/world writable (sticky root-owned like
  `/tmp` is fine). A folder whose metadata can't be read is **untrusted**, never skipped.
- **Windows:** for every folder up to the drive root, the owner must be the current user, SYSTEM, Administrators or TrustedInstaller,
  and no other SID may hold an *allow* with DELETE, WRITE_DAC, WRITE_OWNER, FILE_DELETE_CHILD or generic write/all (nor
  FILE_ADD_SUBDIRECTORY when inherited by subfolders). Entries that are inherit-only don't apply to the folder itself; CREATOR OWNER
  means the (already checked) owner. FILE_ADD_SUBDIRECTORY on *this folder only* is not counted: the stock `C:\` entry for
  Authenticated Users has it, it can't replace or remove an existing folder, and counting it would disable self-update on every
  default Windows. If the ACL can't be read or contains an entry kind the check doesn't understand, self-update is refused with
  that reason (a manual update still works). The evaluation (`acl_problem`) is unit-tested with synthetic ACEs; reading the real ACL
  is Windows-only code that has only been compiled here.

## One version

`mod/info.json` is the only source. After bumping it run `rust/tools/sync-version.sh` (sets
`rust/Cargo.toml` `[workspace.package]` and the three crates in `Cargo.lock`; `--check` only verifies). That one number is what
`ai-engineer cli version`, the desktop About, the bundle / AppImage file names (`package.sh`, `appimage.sh` read `Cargo.toml` and refuse to run if `sync-version.sh --check` fails; `cargo xtask check` runs it too)
and the Windows exe's Details tab (generated in `ai-engineer-desktop/build.rs`) show. `engineer-core/tests/version_sync.rs` fails if
they drift, so run `sync-version.sh --check` (or `cargo test`) before tagging.

## AppImage self-update

An AppImage (`$APPIMAGE` set) updates from the desktop window only (Settings > App & updates), not as a bundle. Release assets:
`AI-Engineer-<version>-x86_64.AppImage` and `AI-Engineer-<version>-x86_64.AppImage.minisig`; `MINISIGN_KEY=... rust/tools/appimage.sh`
signs it with trusted comment `ai-engineer <version> appimage-x86_64 min=<x.y.z>` (`MIN_VERSION=` sets the floor, default 0.2.19: older installs are told to download by hand; `PRERELEASE=1` appends ` pre`, which stable installs refuse). The app downloads both (same host rules as bundles: the
release's own address, redirects only to GitHub's release-asset hosts), verifies the signature with the built-in key, requires the
trusted comment to name the release tag's version and a `min` this install has reached (a replayed older signed file is refused) and a strictly newer version, then
writes the new file next to the running one (exclusive temp + rename, executable; the old file stays as the way back) and offers
**Restart now**. With the placeholder (empty) key everything is refused, as for bundles. Tests: `engineer-core/src/updater_appimage.rs`.

$APPIMAGE is only trusted when the running executable is under $APPDIR and that is a mount (or /tmp/.mount_*); the restart runs with a cleaned environment (no APPIMAGE/APPDIR/OWD/ARGV0, PATH without the old mount).

Only the kernel's mount list is believed: an AppImage run with `--appimage-extract-and-run` (no mount) does not self-update. The restart keeps `AI_ENGINEER_*`, `TERMINAL`, display/session, proxy, `SSL_CERT_*`, `SSH_AUTH_SOCK` and `TZ` variables (path-valued ones lose entries inside the old mount) and drops the rest.
