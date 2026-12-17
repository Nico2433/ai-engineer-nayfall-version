# Plan: Rust helper app with a native desktop UI (2026-12-02)

Status: done (the Rust app is the only app since 2026-12-04; Bun deleted 2026-12-05 and 2026-12-07). Milestones 1-6 are in: `engineer-core`, the `ai-engineer` console and the eframe `ai-engineer-desktop` (tray, wizard, all settings, per-engineer rows), the CLI drivers and MCP, and the updater. Milestone 7 is partly open: packaging, signing and the update/rollback drills exist as scripts and tests, but no release is published and the update key is unset (docs/release.md); no native Windows run is recorded (release.md step 5). The crate map is [../../rust/codemap.md](../../rust/codemap.md). The SDK choices in "Provider SDKs" were dropped for direct HTTP (decisions 2026-12-03).

> Historical: Bun and TypeScript were removed on 2026-12-07; `bun` commands and `*.ts` files named here no longer exist. Current commands: `cargo xtask` (see CLAUDE.md).

Owner decision (docs/decisions.md, 2026-12-02). Port the headless helper first; the desktop app is a second front end on the same Rust core. Bun stays the shipped app until Rust passes compatibility, real-game and native Windows/Linux tests. No protocol, Lua or prompt changes mixed into the port. Supersedes the "no auto-updates" README promise; keep the last Bun downloads (incl. macOS) available.

Size: about 6,700 lines of TypeScript (agent 1,448; config + credentials 1,289; CLI backends 1,131; runner 845).

## Architecture
- Workspace: `engineer-core` (library), `ai-engineer` (console), `ai-engineer-desktop` (GUI). No daemon, webview or HTTP control panel; one front end owns the core at a time; keep the loopback greeting on port 47613; a second launch reveals the window.
- UI: egui/eframe on winit (Wayland + X11), glow renderer. Tray: `tray-icon` on Windows, `ksni` (StatusNotifierItem over D-Bus) on Linux. UI thread + Tokio core worker, bounded command channel, status snapshots. Tray menu: Show, Start/Stop, Quit; close hides only when a tray host exists.
- Providers: tokio, reqwest + rustls, serde, an SSE decoder; the Anthropic Messages wire contract implemented directly (thinking signatures, tool JSON, compaction, caching, betas, usage), local Messages and OpenAI Chat Completions kept distinct.
- Game and CLIs: RCON codec on tokio TcpStream (protocol 5 and `/aie` unchanged); the narrow MCP endpoint on axum (loopback, origin checks, per-run bearer leases, per-turn inventory).
- OS: `keyring` (Windows Credential Manager, Linux Secret Service; Bun interop verified with sentinel tests), `windows` Job Objects + user-only ACLs, `nix` process groups + watchdog, `auto-launch` for login startup (never together with the systemd user service).
- Updates: GitHub Releases of this fork; a minisign-signed manifest (embedded public key) + SHA-256 of the GUI+CLI bundle; staged, switched on exit, previous kept; downgrade/tamper rejected; disabled for package-managed installs.
- Steam Flatpak: the helper runs on the host; config.ini discovery covers Flatpak Steam paths.

## Console parity (owner, 2026-12-03)

The console binary does everything the desktop UI does, for environments without a UI: start/stop/status, pairing code, provider and model listing and choice, keys set/replace/remove (never echoed), game connection and RCON check, behaviour settings (name, humor, cheats, effort/think), app settings (start with the OS, updates: check/apply/policy, version), logs (tail, path), recent activity. Both front ends call the same core commands; a UI feature isn't done until its console command exists and is tested. Interactive `--setup` stays; plus non-interactive subcommands (e.g. `ai-engineer model set <provider> [model]`, `ai-engineer key set <provider>` reading the key from stdin/tty, `ai-engineer status --json`).

Provider SDKs (research 2026-12-03; Anthropic has no official Rust SDK, OpenAI lists async-openai as community):
- Anthropic: `threatflux-anthropic-sdk` 0.6 (MIT; SSE, tools, signed and redacted thinking, 1h cache, betas, effort, context management, compaction, fallbacks; unknown blocks and fields kept; `checked_replay(ReplayUnknownPolicy::Preserve)`; raw `request_stream` for local servers with another dialect). The conversation keeps the provider-native content array as stored JSON (signatures appended without trimming, empty thinking with a signature kept); incomplete streams fail closed; betas, caching, compaction and effort gated per endpoint/model; usage kept raw (cumulative in streams, cache reads vs 5 min/1 h writes), cost from a versioned price table.
- OpenAI-compatible: `async-openai` 0.43 (MIT; Chat Completions with tools, streaming, reasoning_effort, custom base URL and headers); BYOT with serde_json::Value on input and streamed output for provider extensions (OpenRouter, vLLM, llama.cpp, LM Studio).
- Not chosen as the source of truth: rig-core (closest multi-provider crate; its raw document could back a fallback), genai, llm.

## Milestones (estimate: 14-23 person-weeks for one engineer; agent time differs)
1. Freeze a Bun reference; map every TS test to a Rust test or shared fixture; spike tray, keyring interop and Windows Job Objects first.
2. Settings, console setup, profiles, credentials, single instance, persistence, RCON. Bun → Rust → Bun on a disposable install keeps pairing, profile, keys, histories.
3. Runner and agent, local model first: same game effects, provider input bytes and persisted state on scripted traces (UTF-16 length semantics, ordering); small-model smoke and planet evals against the Bun baseline.
4. Claude and OpenAI adapters, pricing, effort, retries, cancellation; golden requests and fragmented SSE fixtures.
5. CLI drivers and MCP with all lockdowns; Windows Job Object assigned before resume; Linux watchdog.
6. Desktop UI (design A + C's wizard and next-step lines + B's tray menu; collapsible recent activity; no theme selector in v1; mockups in docs/design/rust-app/; UI tested by @pilot (linux-native-qa: the real egui window on a private Xvfb display, works with the desktop locked) with @designer for design fixes) with the same setup validation and write transactions as --setup; start/stop, profiles, credentials, RCON, pairing, login startup, updates; tested on Windows, KDE/GNOME Wayland, X11, Steam Flatpak.
7. Packaging, signing, update and rollback drills; smoke/eval/test-cli drive the Rust binary; opt-in beta before switching the default.

Builds: pinned toolchain and Cargo.lock; local builds CPU-limited (`cargo build -j 4`, `CARGO_BUILD_JOBS`); Windows cross-built from Linux (x86_64-pc-windows-gnu, MinGW) and tested on native Windows; GUI deps out of core builds.
