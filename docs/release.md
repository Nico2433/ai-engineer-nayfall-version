# Releasing the Rust app (packaging, signing, updates)

Status (2026-12-19): 0.2.76 to 0.2.78 are published on GitHub, unsigned and built with an empty update key, so those apps refuse every update. The key is built in since then (`UPDATE_PUBLIC_KEY` in `rust/crates/engineer-core/src/updater.rs`) and the CI signs after the owner's approval: the first release after 0.2.78 is the first signed one and is installed by hand. The `release`, `sign` and `portal` jobs and the drills of step 5 have not run for real yet.

Nothing here publishes anything by itself.

**Two ways to release.** The normal one is **CI** (next section): a `v*` tag builds everything on GitHub, the owner approves, CI signs and publishes. `rust/tools/release.sh` (steps 2-3 below) stays as the fully local fallback; `rust/tools/sign-release.sh` signs a CI draft on the owner's PC when CI signing is not wanted.

## Before the final tests of every release (owner's rule, 2026-12-19)

In this order; the final test run starts only when the first three are done, because everything they change has to be tested.

1. **Clean up what changed since the last tag** (`git diff v<last>..HEAD`): duplicated logic merged into its one owner, dead code and leftovers of tries removed, files split that passed about 800 lines, each helper in the module the codemap gives it, no item, planet or mod name lists, the cost per tick of new code measured.
2. **Audit it** with someone who didn't write it (bugs, multiplayer determinism, old saves, permissions); what it finds is fixed and looked at again. Anything that comes in after the audit gets the same two steps, however small.
3. **Documents**: what they say is what the mod and the app do today. `CLAUDE.md`, `AGENTS.md`, `README.md`, `PORTAL.md`, the codemaps, `docs/`, the in-game help and tool texts, the changelog (short lines). Finished plans are cut down to what still matters or removed (git keeps them); nothing is told twice.
4. **Final tests**: the whole game suites, with and without the owner's mods and Space Age, saves of the last two versions, the app smoke, the Qwen eval, `check`, the CI build. What fails is explained with evidence, never called flaky without comparing with the last release under the same load.
5. A test build for the owner, who tries it and says when to publish.

## 0. Releasing with CI (the normal way)

`.github/workflows/release.yml` (on a pushed `v*` tag) and `.github/workflows/portal.yml`:

1. **check** (Ubuntu): tag == `mod/info.json` version, the changelog has the version, `cargo xtask check` (version sync, mod layout rules, fmt, `cargo check`, the workspace tests; nothing needs Factorio, a model or a keyring, `AI_ENGINEER_NO_KEYRING=1`) and clippy `-D warnings` (informational only, it doesn't block: it isn't clean today, see the step's comment). A warning says when `UPDATE_PUBLIC_KEY` is still empty (it doesn't fail).
2. **linux** (Ubuntu): mod zip (`cargo xtask mod package`), the Linux bundle and its update manifest (`package.sh x86_64-unknown-linux-gnu`), the AppImage (`appimagetool` 1.9.1 and the type2 runtime 20251108, downloaded from their official releases and checked against pinned SHA-256 sums in the workflow).
3. **windows** (windows-latest): the `x86_64-pc-windows-gnu` target (the name the updater uses for Windows; the *GNU-host* toolchain of the channel in `rust-toolchain.toml`, with the runner's MinGW-w64: on an MSVC host `embed-resource` would build the icon/version resource with RC.EXE as a `.lib` that GNU `ld` can't read), the unit tests of `engineer-core`, `ai-engineer` and `ai-engineer-desktop` (`--test-threads=1`), then the single `AI-Engineer-<version>-windows.exe` with its icon and version resource. This replaces the unit-test part of `winvm.sh`; the VM drills that remain are the program checks (no console window, ACL of `credentials.json`, the signed update itself).
4. **release**: checks every binary embeds the same mod zip and every manifest matches its files, writes `SHA256SUMS.txt` (all assets) and creates the **draft** release with the changelog as notes: AppImage, Windows exe, mod zip, the manifest and the files it names, `SHA256SUMS.txt`. The app ignores drafts. A re-run replaces an earlier draft of the same tag, never a published release.
5. **sign**: runs in the GitHub environment `release-signing` and **waits for the owner's approval**. Then it puts the key from the environment's secrets in a private temp file (umask 077, shredded afterwards even on failure), and runs `rust/tools/sign-release.sh --yes vX.Y.Z`: downloads the draft, verifies SHA-256 against `SHA256SUMS.txt` and the manifests, signs each manifest, the AppImage and the exe (the trusted comments the updater expects), checks every signature against the public key built into the app, uploads the `.minisig` files and publishes the release.
6. **portal**: `portal.yml` (called from release.yml, since a publish by the workflow token fires no `release` event) downloads the published mod zip, checks it against `SHA256SUMS.txt` and uploads it to the Factorio mod portal with the secret `FACTORIO_PORTAL_KEY` (`init_upload`, or `init_publish` the first time with `PORTAL.md` as description). It fails with a clear message when the secret is missing. It also starts on `release: published` (a release published by hand) and by hand with a tag (Actions > portal > Run workflow).

A run started by hand (Actions > release > Run workflow) on a branch only does check, linux and windows: it never creates a release. Use it to try the pipeline.

### One-time setup (owner)

1. **Update key pair.** With minisign 2.x (that is what Arch ships now) pass **`-E`**: without it the key is SLH-DSA and the app's verifier (`minisign-verify`, Ed25519) can't read it.
   ```sh
   mkdir -p ~/.minisign && minisign -G -E -p ai-engineer-update.pub -s ~/.minisign/ai-engineer-update.key   # use a password
   ```
   The public key is the second line of the `.pub` file (starts with `RW`). Put it into `UPDATE_PUBLIC_KEY` in `rust/crates/engineer-core/src/updater.rs` (done on 2026-12-19, for releases after 0.2.78), commit, push. The secret key stays on your disk too (backup it offline): CI holds a copy only as an environment secret.
2. **The signing environment** (Settings > Environments > New environment `release-signing`):
   - *Required reviewers*: you. (Untick "Prevent self-review" if you are the only one, or the job can never be approved.)
   - *Deployment branches and tags*: "Selected branches and tags", add the tag rule `v*` (and nothing else).
   - Or with the CLI (replace `<your-id>` with your numeric user id, `gh api user --jq .id`):
     ```sh
     gh api -X PUT repos/Nico2433/ai-engineer-nayfall-version/environments/release-signing --input - <<'EOF'
     {"reviewers":[{"type":"User","id":<your-id>}],"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}
     EOF
     gh api -X POST repos/Nico2433/ai-engineer-nayfall-version/environments/release-signing/deployment-branch-policies -f name='v*' -f type=tag
     ```
3. **The two environment secrets**, read from files so they never touch your shell history or a command line:
   ```sh
   gh secret set MINISIGN_SECRET_KEY --env release-signing < ~/.minisign/ai-engineer-update.key
   gh secret set MINISIGN_PASSWORD   --env release-signing < ~/.minisign/password.txt    # the key's password alone in a file (rm it after); no trailing newline needed
   ```
   `minisign -S` reads the password from stdin when it isn't a terminal (checked with minisign 2.0.1: right password signs, wrong one exits 2). If you would rather keep no password in GitHub, create a **CI-only key** with `minisign -G -E -W` (no password), put *its* public key in `UPDATE_PUBLIC_KEY`, set only `MINISIGN_SECRET_KEY` and no `MINISIGN_PASSWORD`. The trade-off: anyone who can run a job in that environment, or reads the secret, can sign without a password; your approval is then the only gate. Keep your password-protected key for the local fallback only if its public key is the one in the app (there is one key per app build).
4. **The portal secret** (repository secret, used by `portal.yml`):
   ```sh
   gh secret set FACTORIO_PORTAL_KEY < ~/.config/factorio-mod-portal.key   # usages "ModPortal: Publish Mods" and "Upload Mods"
   ```
5. **Protect the tags**: Settings > Rules > Rulesets > New tag ruleset, target tags `v*`, enforcement active, rules *Restrict creations*, *Restrict updates* and *Restrict deletions*, bypass list: only you. (Classic "tag protection rules" do the same.) A `v*` tag runs the workflow file *of the tagged commit*, so whoever can create such a tag could change the pipeline: only you may.
6. **Actions settings**: Settings > Actions > General: *Fork pull request workflows*: require approval; *Workflow permissions*: read-only (every job asks for what it needs). The workflows have no `pull_request` or `pull_request_target` trigger and run only on tag pushes (and the two manual starts, which need write access to the repository).

### Each release (owner)

1. Bump `mod/info.json`, run `rust/tools/sync-version.sh`, write the changelog entry, verify (`rust/tools/xtask.sh check`, your usual tests), commit, `git push origin main`.
2. `git tag -a vX.Y.Z -m "AI Engineer (Nayfall version) X.Y.Z" && git push origin vX.Y.Z`.
3. Wait for check, linux, windows and release to turn green (the draft appears on the releases page; look at it if you like).
4. When **sign** shows "Waiting for review": open the run, look at the commit (it must be yours) and the draft, then **Review deployments > release-signing > Approve and deploy**. CI signs, publishes, and uploads the mod to the portal. Done.

If it goes wrong: a failed run before sign leaves at most a draft (fix, delete the draft and the tag, tag again, or re-run: a draft is replaced). A failed sign step after the upload but before publishing leaves a draft with `.minisig` files: `gh release delete-asset vX.Y.Z <file>.minisig` for each, or delete the draft, and re-run.

### Fallbacks

- **Sign the CI draft on your own PC** (no key in GitHub; skip approving the `sign` job, or don't create the environment, it will fail waiting): `MINISIGN_KEY=~/.minisign/ai-engineer-update.key rust/tools/sign-release.sh vX.Y.Z` (`--dry-run` only downloads and verifies). It downloads the draft into a private temp dir, verifies, signs (minisign asks the password for each of the manifest, AppImage and exe), uploads the `.minisig` files and, after you say yes, publishes with your own login, which starts `portal.yml` by the `release: published` event. It refuses when the tag isn't the version on `origin/main`, when the release isn't a draft, when any `.minisig` is already there, or when `UPDATE_PUBLIC_KEY` is empty in the tag.
- **All local**: `rust/tools/release.sh` (below), builds and publishes from your machine.

## 1. Create the update keys (owner, once)

The app verifies a minisign signature on each release's manifest with a public key built into the binary
(`UPDATE_PUBLIC_KEY` in `rust/crates/engineer-core/src/updater.rs`). It holds this fork's key since 2026-12-19, so
0.2.78 and older refuse updates and the first version with it is installed by hand. An app built with an empty key refuses all updates ("no update key built in").

```sh
minisign -G -E -p ai-engineer-update.pub -s ~/.minisign/ai-engineer-update.key   # asks for a password: use one; -E = Ed25519, which the app verifies (minisign 2.x defaults to SLH-DSA)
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
