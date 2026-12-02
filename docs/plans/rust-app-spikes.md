# Rust app: milestone 1 spikes (2026-12-02)

Code: `rust/` workspace (toolchain pinned to 1.100.1 in `rust/rust-toolchain.toml`, `Cargo.lock` committed, `cargo fmt` + `cargo clippy --all-targets -D warnings` clean on Linux and `x86_64-pc-windows-gnu`). Machine: KDE Plasma on Wayland (`XDG_CURRENT_DESKTOP=KDE`). All commands used `-j 4`.

## Tray + window (`crates/ai-engineer-desktop`): works
- eframe 0.33 (glow, wayland + x11) window + `ksni` 0.3.8 (blocking) tray with Show / Start-Stop / Quit; `zbus` checks `org.kde.StatusNotifierWatcher` has an owner (`tray_host`). Close request: hide when `tray_host`, minimize otherwise; Quit only from tray/button.
- Run 12 s (`SPIKE_EXIT_SECS=12`): `tray_host=true`, `tray spawn: ok`; D-Bus showed `org.kde.StatusNotifierItem-<pid>-1` owned by the process and the watcher's `RegisteredStatusNotifierItems` listed it; the process exited on the timer. Not verified (no screen): icon rendering, menu clicks, the hide-on-close visual. Test those by hand on KDE/GNOME/X11 in milestone 6.
- Windows (`tray-icon`) not spiked: the dependency was dropped until milestone 6 (it was unused). GNOME has no tray host by default: the minimize path covers it.

## Keyring interop with Bun.secrets: works, but NOT through the `keyring` crate
- Bun stores Secret Service items with attributes `xdg:schema=com.oven-sh.bun.Secret`, `service`, `account` (= the `name` in `credentials.ts`), label `service/name`.
- The `keyring` 3.6 crate uses other attributes (`service`, `username`, `application`): item written by Rust was **invisible** to `Bun.secrets.get` (null). So the core must use the `secret-service` crate (v5, blocking, DH encryption) with Bun's attributes on Linux (`engineer_core::spikes::secret::linux`).
- With that scheme, tested with service `ai-engineer-spike-test`: Bun write -> Rust read OK; Rust write (non-ASCII `é✓`) -> Bun read OK; Rust overwrite of a Bun item -> Bun reads the new value (replace=true, no duplicate: 3 items for 3 names); Rust delete of Bun's item OK; Bun delete of a Rust-created item OK, Rust then sees none. All sentinels deleted (0 left in `secret-tool search`).
- Same service/names as the TS app: `service = "ai-engineer"`, names from `credentialName(appId, slot, endpoint, id)`. Not tested here: Windows (Bun writes Credential Manager entries; verify target/blob naming on native Windows with `keyring`'s windows-native or the `windows` crate) and macOS (not in the Rust plan).
- `keyring` 4.x is a different, split API (`keyring-core` + store crates); not evaluated.

## Windows cross build: works with mingw-w64
- `rust/.cargo/config.toml` sets `linker = "x86_64-w64-mingw32-gcc"` for `x86_64-pc-windows-gnu` (also `dlltool` from the same package is needed; it was missing before mingw-w64-gcc was installed: `dlltool` not found).
- `cargo build --release --target x86_64-pc-windows-gnu --workspace --bins --examples`: OK. Sizes: `ai-engineer.exe` 276 KB, `ai-engineer-desktop.exe` 4.8 MB (placeholder tray; debug 110 MB), `keyring_spike.exe` 328 KB, `autolaunch_spike.exe` 309 KB, `job_spike.exe` 366 KB.
- Job Object spike (`spikes/job.rs`, `windows` 0.61): kill-on-close job + assign. Compiles and clippy-clean; **not run** (no Windows here; `wine` exists but would need a prefix, skipped). The spike assigns after a plain spawn; milestone 5 must use `CREATE_SUSPENDED`, assign, then resume.

## Auto-launch: works, with a caveat
- `auto-launch` 0.5 writes `~/.config/autostart/<name>.desktop` (Type/Name/Exec with args, `Terminal=false`) and removes it on `disable()`. **It ignores `XDG_CONFIG_HOME`**: it uses `$HOME/.config/autostart` and fails (`NotFound`) when `$HOME/.config` doesn't exist. My first run therefore wrote and then removed the entry in the real autostart folder (net effect none: the same 5 files before and after); the documented run used a temp `HOME` with `.config` created.
- Decision for the real code: write the `.desktop` file ourselves (honour `XDG_CONFIG_HOME`, `Exec` quoting, no systemd service alongside) or keep the crate only for Windows (registry Run key).
