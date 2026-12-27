# Releasing

Versions 0.2.76 to 0.2.78 were unsigned and refuse updates. Install a signed release by hand. The first was 0.2.79, published through `release`, `sign` and `portal`. A real self-update is still [to be tried](roadmap.md#app).

**0.2.80 is the next to publish; 0.3.0 is the restructuring** to the [architecture](architecture.md#moving-to-it) and nothing else (owner, 2026-12-27). The test builds of 0.2.80 up to 2026-12-26 called themselves 0.3.0: the owner and one friend have one, and theirs is replaced by a lower number. Use 0.2.79 as the last release for the review. Once 0.2.80 is public, prove the signed update and restart from an installed 0.2.79 to 0.2.80. A simulated download doesn't prove that path.

Nothing is published without the owner's OK.

## Before the final tests of every release

The owner's rules (2026-12-19, the roadmap on 2026-12-20). In this order; the final test run starts only when the first four are done, because everything they change has to be tested. Steps 3 and 4 are the `documenter` agent's (its only job, owner 2026-12-20): it runs once per release, because its model costs many tokens: one call with everything that changed since the last tag (what was tried and dropped too), and corrections in that same session, never a new one. It edits documents only; what it writes is read before the final tests. Where it finds code that disagrees with the docs and can't settle it, each finding goes to a `fixer` (owner 2026-12-20), in lanes that don't share files, before the final tests.

1. **Clean up what changed since the last tag** (`git diff v<last>..HEAD`): duplicated logic merged into its one owner, dead code and leftovers of tries removed, files split that passed about 800 lines, each helper in the module the codemap gives it, no item, planet or mod name lists, the cost per tick of new code measured.
2. **Audit it** with someone who didn't write it (bugs, multiplayer determinism, old saves, permissions); what it finds is fixed and looked at again. Anything that comes in after the audit gets the same two steps, however small.
3. **Documents** say what the mod and the app do today: `CLAUDE.md`, `AGENTS.md`, `README.md`, `PORTAL.md`, the codemaps, `docs/`, the in-game help and tool texts, the changelog (short lines, for players). Finished plans are removed, after moving what still matters; nothing is told twice.
4. **The roadmap** ([roadmap.md](roadmap.md)) is checked item by item against the code. Remove finished work (it belongs in the changelog), add new findings and give each remaining item its state: `open`, `in progress` with its branch, `blocked` and on what, or `tried and dropped` and why.
5. **Final tests:** every game suite (`xtask list` shows them; the newer ones, `grow`, `layout-dir`, `lines-race`, `far-stock`, `autopilot` and `block-bus`, too), with and without the owner's mods and Space Age, keep-busy, goals and lines with furnaces whose recipe must be set (`RECIPE_FURNACES=1`), saves of the last two versions (`OLD_REF=v0.2.79 test migration`, and the one before it), the opt-in vehicle-ammo cases (`CASE=vehammo test defense`), the app smoke (also with `SMOKE_FAKE_MODEL=1`, else two of its checks are skipped; it exits 3, not a pass, when it skipped because an app is open: build the app, then `bwrap --dev-bind / / --unshare-net env XTASK_NO_LIMITS=1 SMOKE_FAKE_MODEL=1 rust/tools/xtask.sh smoke-app` gives it a network of its own), the Qwen eval, `check`, the CI build. What fails is explained with evidence, never called flaky without comparing with the last release under the same load.
   A plain run doesn't cover these ways of playing, so run them too (`suite-record` asks for each, by name):
   - `USE_BASE=1 test autopilot`: engineers taking from the force's production (the setting is off by default);
   - `TEST_SPACE_AGE=1` on `game`, `game-agent`, `goals`, `far-stock`, `opening`, `join`, `audit`, `keep-fed` and `where-is-it`;
   - `JOIN_BUS=1 test join`: someone joins while a bus is being built;
   - `BUS_DIR=0`, `1` and `3`, and `BUS_MIRROR=1`, on `bus-turned` (a plain run is one way round);
   - `long-run` (which needs `RUN_OUT=<folder>`) only with the seed, length and way of playing a floor is for (`suites/long_run/floor.rs`), and fails when too little science was done at the end: `MAP_SEED=1177`, `MAP_SEED=90210`, `ENGINEERS=2 MAP_SEED=1177`, `RESPECT_POLLUTION=0 MAP_SEED=1177` and `TEST_SPACE_AGE=1 MAP_SEED=90210 RUN_HOURS=4`. Any other long run doesn't count. Every long run, with a floor or without, fails when it built more than 10 times on one spot, held one aim for more than 10 minutes with nothing new built or researched, went 10 minutes with no new aim or 30 with nothing new built, researched or made, or made nothing for a half hour of what it made before; `opening`, `autopilot`, `goals` and `planet-goals` are asked the first of these at their end.

   What `suite-record` counts: the whole suite (a selector, or `defense` without `FACTORIO_MODS`, makes a run `part`); a suite that was red on the commit passes only after three greens in a row, and leaving itself out later clears no red; the red's error is printed beside its name. `plan-all` runs twice, with the mods folder and without (`plan-all FACTORIO_MODS=`, its own row). A run that failed on time limits alone, on a loaded machine, is written `slow`: run it again with a core to itself (`QUIET=1`), and that answer counts. An error in the game's log beside a time limit is a red, and no rerun drops it.

   Run the longest first: `planets`, `defense`, `soak` (a fixed half hour), `block-bus`, `planet-goals`, `fluid-lines`, `outposts`, `game`. With three at a time, a long one started late runs on alone: from the durations of the round of 2026-12-24, the order it ran in (`soak` near the end) gives 116 minutes, longest first 97.
6. **A test build for the owner**, in `.local/test-build-<version>/`: `rust/tools/xtask.sh mod package`, `rust/tools/package.sh`, `rust/tools/appimage.sh`. They try it and say when to publish. Each new test build replaces the old one: delete older test builds, build leftovers (`runs/build*`, `rust/dist`) and the Rust `target/` of merged worktrees (owner, 2026-12-21).

## After every test build

The owner's rule (2026-12-23): every engine (search, planning, routes, combat, building, crafting, transfers, production layouts, and the services under them: caches and budgets, claims, messages, permissions) has one owner, so that a change or an optimization is made in one place. Once a test build is handed over, before new features go on:

1. Read-only audits of the code of that build, one per area, each naming the owner of every rule, where it is written again, and the real case in which the two answers differ. The list of areas is the one above; what an audit couldn't check is said. `check` refuses what it can see (a game write with no engine, a row with several, an input read beside its engine, a copy or a sum written twice); the audit reads for what it can't:
   - Do two engines, each going through its own row, contradict each other (upkeep filling a gun slot the kit empties)?
   - Is something right today only because one writes last, or because a caller has an exception of its own?
   - Who asks an engine and then adds a condition, a fallback or a number of its own?
   - Who switches a thing off, and who puts it back, when the engineer leaves, dies or the goal is stopped?
   - What do two engineers, or two owners, do on the same thing?
   - Which lines of `check`'s lists could now be asked of their engine instead?
2. Each finding checked in the code, then merged into its owner, a failing case first where a player could notice. What is a different question stays, with the reason.
3. What is left goes to the roadmap, with file and line.

The `documenter` runs once, before the release (steps 3 and 4 above), not after each test build.

## Publishing (CI)

The release is made from `main`: `development` is merged into it once the owner has tried the build and said OK, through a pull request the owner merges (GitHub rulesets, 2026-12-21: `main` takes changes by pull request only and can't be deleted or force-pushed; `development` can't be deleted or force-pushed; `v*` tags only by the owner).

1. Bump `mod/info.json`, the only source of the version, and run `rust/tools/sync-version.sh`. Changelog entry, `check`, commit on `development`, `git push origin development`, then the pull request `development` → `main`, merged by the owner.
2. `git tag -a vX.Y.Z -m "AI Engineer (Nayfall version) X.Y.Z" && git push origin vX.Y.Z`.
3. `.github/workflows/release.yml` checks, builds the Linux and Windows files and makes a **draft** release with `SHA256SUMS.txt`. CI and the local release use `rust/tools/release-notes.sh` for the download links and the current changelog section.
4. The job **sign** waits. The owner looks at the commit and the draft, then *Review deployments > release-signing > Approve and deploy*. It refuses a draft whose `SHA256SUMS.txt` isn't the one the `release` job made, then signs, publishes, and `portal.yml` uploads the mod to the Factorio portal.

5. **Update the portal description by hand.** Both [portal.yml](../.github/workflows/portal.yml) and [release.sh](../rust/tools/release.sh) send [PORTAL.md](../PORTAL.md) only when first publishing the mod. Later uploads send the zip, not the description. Paste the current text into the mod's description on the portal and save it.

A run started by hand on a branch only checks and builds: use it to try the pipeline.

**If it fails** before signing, there is at most a draft: fix, delete the draft and the tag, tag again, or re-run (a draft is replaced, a published release never). If it fails between signing and publishing, delete the draft's `.minisig` files and re-run.

**Sign a CI draft locally:** `MINISIGN_KEY=~/.minisign/ai-engineer-update.key rust/tools/sign-release.sh vX.Y.Z` signs and publishes the draft from the owner's PC. It prints the sha256 of the draft's `SHA256SUMS.txt`: before typing the key's password, compare it with the one in the summary of the tag's `release` job.

**Without CI:** set `MINISIGN_KEY` for both runs of `rust/tools/release.sh`: `--dry-run` first, then `--reuse-build` at the same commit. It runs `cargo xtask check` and asks `cargo xtask suite-record` for every suite's last full run on that commit (`--without-suites` publishes anyway; run `suite-record` before pushing a tag, since CI runs no game suite). Without the key the script can publish unsigned files. `--no-portal` or `--no-github` skips one destination. The portal key comes from `~/.config/factorio-mod-portal.key`.

## Keys and settings (owner, once)

- **Update key:** `minisign -G -E` (Ed25519, the only kind the app reads). The public half is `UPDATE_PUBLIC_KEY` in `rust/crates/engineer-core/src/updater.rs`. The secret half and its password stay offline, plus a copy as secrets of the GitHub environment `release-signing`: `MINISIGN_SECRET_KEY` and `MINISIGN_PASSWORD`. Whoever has them can push an update to every installed app.
- **The environment** requires the owner's review and allows only tags `v*`. A tag ruleset lets only the owner create, move or delete `v*` tags, because a tag runs the workflow of its own commit.
- **Portal:** `FACTORIO_PORTAL_KEY` (usages *Publish Mods* and *Upload Mods*), a secret of the environment `mod-portal`. A repository secret can be read by a workflow pushed to any branch. Until the move below is done, the repository secret is what's used.
- **Losing the update key** means every player reinstalls by hand. **Changing it:** release N carries the new public key and is signed with the old one; N+1 is signed with the new one. Keep the old one while versions before N are in use.

### Moving the portal key to its environment (once)

1. *Settings > Environments > New environment* `mod-portal`. Under *Deployment branches and tags* choose *Selected branches and tags* and add two rules: the tag `v*` and the branch `main`.
2. Make a new API key on factorio.com with the two usages, revoke the old one, put the new one in `~/.config/factorio-mod-portal.key` and run `gh secret set FACTORIO_PORTAL_KEY --env mod-portal < ~/.config/factorio-mod-portal.key`.
3. Delete the repository secret: `gh secret delete FACTORIO_PORTAL_KEY`.
4. Test, once `main` has the `portal.yml` that names the environment: `gh workflow run portal.yml --ref main -f tag=v<last published>`. The step *The secret is there* passes and the portal grants the upload request. If that version is already on the portal, only the upload itself fails.

`release.yml` still names the secret when it calls `portal.yml`, on purpose: without that line the called job gets an empty key.

## What is in a release

| File | For |
|---|---|
| `AI-Engineer-<version>-x86_64.AppImage` | Linux, window and console (`cli`) |
| `AI-Engineer-<version>-windows.exe` | Windows, one file, window and console (`cli`) |
| `ai-engineer-nayfall_<version>.zip` | The mod, the same bytes the apps carry: players of one game need identical ones |
| `SHA256SUMS.txt` | Their sums |
| `<AppImage>.minisig`, `<exe>.minisig` | The app's own update: it refuses a file without its signature |

These six and nothing else: CI and `sign-release.sh` stop on any other file. (0.2.79 also carried the Linux programs loose and their manifest: nobody installs those.)

## How the app updates itself

The app reads GitHub's latest release, never a draft or pre-release. It downloads the newer AppImage or Windows file and its `.minisig` from this repository's releases. It verifies the file with the key **built into the installed app** and checks the signed platform, version and minimum supported version. The new file goes beside the old one, which stays as the way back. *Restart now* starts the new one.

Only those one-file installs update themselves. A copy that runs from a folder of programs is told, in the window and by `update`, to download the single file from the releases page.

Refused, with the reason said: a folder that others can write to, an AppImage run with `--appimage-extract-and-run` (it counts as not a one-file install). What is trusted on disk and why is in the comments of `updater.rs`, `updater_fs.rs` and `updater_appimage.rs`.

## Checking Windows without a Windows PC

`rust/tools/winvm.sh` builds the Windows file and the unit tests and runs them in the local Windows test VM (`VM_DIR`): the tests, the console commands, a start without a console window, the settings folder and the permissions of `credentials.json`. CI runs the unit tests on Windows too. Only a signed update is left to try by hand.
