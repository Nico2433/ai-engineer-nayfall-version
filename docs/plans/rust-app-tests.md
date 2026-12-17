# Rust port: test inventory (updated 2026-12-03, after the remaining ports (detect, CLI profiles, cheats/effort, mod settings, protocol))

Status: historical. The migration these pages tracked is finished (Bun and TypeScript removed 2026-12-07); the body is kept as written and is not updated. Current structure: [rust/codemap.md](../../rust/codemap.md); current commands: `rust/tools/xtask.sh list`.

> Historical: Bun and TypeScript were removed on 2026-12-07; `bun` commands and `*.ts` files named here no longer exist. Current commands: `cargo xtask` (see CLAUDE.md).

Counted with `bun test app`: **282 TS tests in 25 files**. `app/test/fakes.ts`, `fake-cli.ts` and `tool-catalog.ts` are helpers. The `64` in `app/test/codemap.md` is stale.

Port status: **278 of 282** TS tests ported (`[x]` below). The Rust suite (`cargo test -p engineer-core`) also has tests with no TS counterpart: RCON (9), the Messages SSE backend (6), the Claude wire goldens in tests/golden.rs (5 + 1 opt-in live), the OpenAI stream fixtures (2), console subcommands (10, in the ai-engineer crate), the CLI drivers' extra tests (the MCP batch/host checks, tests/cli_real.rs opt-in), setup flow (10), interop with the Bun app (3 + 1 ignored), prompt parity (4), and the six **parity traces** below. Not ported inside a ported file: `config` 3 (two spawn bun children, one greps source) and `credentials` 1 (the Bun child helper's environment).

A Rust test keeps the TS test's name in snake_case so the mapping stays greppable.

## Unit/integration tests (`app/test/*.test.ts`)

| TS file | Tests | Ported | Rust target | Shared fixture / double |
| --- | ---: | ---: | --- | --- |
| `agent.test.ts` | 40 | 40 | engineer-core tests/agent.rs | FakeApi, TestHooks |
| `cheats-effort.test.ts` | 9 | 9 | engineer-core tests/effort.rs | golden requests |
| `cli-profiles.test.ts` | 12 | 12 | engineer-core tests/profiles.rs (checks) + tests/cli_profiles.rs | unit |
| `cli.test.ts` | 36 | 36 | engineer-core tests/cli.rs + tests/cli_exit.rs (fake CLI: tests/support/fake_cli.rs); real CLIs opt-in in tests/cli_real.rs | fake-cli |
| `config.test.ts` | 31 | 28 | engineer-core tests/config.rs | MemStore + temp data dir |
| `credentials.test.ts` | 11 | 10 | engineer-core tests/credentials.rs | MemStore; Secret Service in tests/interop.rs |
| `detect.test.ts` | 20 | 20 | engineer-core tests/catalog.rs (saved settings) + tests/detect.rs (detection) | unit |
| `handoff-safety.test.ts` | 7 | 7 | engineer-core tests/handoff.rs | history JSON files |
| `handoff.test.ts` | 7 | 7 | engineer-core tests/handoff.rs | history JSON files |
| `instance.test.ts` | 2 | 2 | engineer-core tests/instance.rs (+ interop.rs vs Bun) | loopback port |
| `mod-settings.test.ts` | 3 | 3 | engineer-core tests/mod_settings.rs (src/modsettings.rs) | unit |
| `model-picker.test.ts` | 6 | 6 | engineer-core tests/runner_more.rs | FakeGame, FakeSwitcher |
| `openai.test.ts` | 5 | 5 | engineer-core tests/openai.rs (scripted local HTTP server) | HTTP server |
| `profiles-safety.test.ts` | 5 | 5 | engineer-core tests/profiles.rs | temp data dir |
| `profiles.test.ts` | 9 | 9 | engineer-core tests/catalog.rs | MemStore |
| `protocol.test.ts` | 3 | 3 | engineer-core tests/mod_settings.rs | FakeGame |
| `resume.test.ts` | 3 | 3 | engineer-core tests/runner_more.rs | HangingApi, FakeGame |
| `runner-final.test.ts` | 5 | 5 | engineer-core tests/runner_more.rs | FakeGame + FakeApi |
| `runner-state.test.ts` | 4 | 4 | engineer-core tests/runner_more.rs | FakeGame + FakeApi |
| `runner.test.ts` | 35 | 35 | engineer-core tests/runner.rs | FakeGame + FakeApi |
| `setup.test.ts` | 2 | 2 | engineer-core tests/setup.rs (RCON ini) + tests/tools.rs (validation) | scripted Host |
| `switch-safety.test.ts` | 7 | 7 | engineer-core tests/switch.rs | FakeGame + FakeSwitcher |
| `switch.test.ts` | 7 | 7 | engineer-core tests/switch.rs | FakeGame + FakeSwitcher |
| `tips.test.ts` | 10 | 10 | engineer-core tests/tips.rs | unit |
| `tools.test.ts` | 3 | 3 | engineer-core tests/tools.rs (catalog from tests/fixtures/tools.json) | tools.json |
| **Total** | **282** | **278** | | |

## Parity with the TS app (`rust/crates/engineer-core/tests/parity.rs`)

`rust/tools/gen-traces.ts` runs six scripted scenarios through the TS runner and agent (fake game, fake model) and writes `tests/fixtures/traces/<name>.json`: the ordered game effects (said, statuses, tool calls, terminal lines, polls), every request sent to a model (system prompt, tools, history: compared as JSON text, key order included), the OpenAI translation of them, and the bytes of the conversation file, the previous-history file and the runner state. The Rust test replays the same scenario and must reproduce all of it. Scenarios: `claude_basic` (cost, thinking, usage), `claude_events` (every event kind, two players, name, keep-busy, world notes and tips, stop), `local_flow` (nudges, give/insert claims, cheats, keep-busy), `openai_flow` (plain request, translation), `switch_handoff` (Claude -> local -> Claude, summaries, previous file, a failing retry path), `restart_state` (a restarted runner resumes from its state file). A negative control (an altered fixture) fails as it should.

## Cross-checks with the Bun app (`tests/interop.rs`)

- settings and credentials written by the TS app load identically here, and the other way round; the single-instance claim sees across the two apps; a `#[ignore]` Secret Service sentinel test (run by hand).

## Real-game harnesses (`scripts/*.ts`, need Factorio)

`smoke-app` now drives either app: `bun run smoke:app` (Bun) and `bun run smoke:rust` (the Rust binary); with `SMOKE_FAKE_MODEL=1` a fake model server stands in for the owner's llama (the same for both apps, so each parser accepts what the other's does). Run on 2026-12-02 against a real Factorio test server: both apps pass (pairing, in-game and terminal model lists, a reply, secret-free config, 0600 credentials). The others stay TS reference harnesses until the Bun app is retired.

| Script | Alias |
| --- | --- |
| `test-tasks.ts` | |
| `test-corpse.ts` | |
| `test-planets.ts` | |
| `test-planet-goals.ts` | |
| `test-outposts.ts` | |
| `test-fluid-lines.ts` | |
| `test-game.ts` | |
| `smoke-app.ts` | |
| `test-autopilot.ts` | |
| `test-goals.ts` | |
| `test-pollution.ts` | |
| `test-bus.ts` | |
| `test-bus-turned.ts` | |
| `test-smelter.ts` | |
| `test-layout-dir.ts` | |
| `test-grow.ts` | |
| `test-route.ts` | |
| `test-stash.ts` | |
| `test-order.ts` | |
| `test-cli.ts` | |
| `test-lines.ts` | |
| `test-lines-race.ts` | |
| `test-startup.ts` | |

## Per-test mapping (TS test name -> Rust test with the same snake_case name)


### agent.test.ts (40, ported 40) -> engineer-core tests/agent.rs

- [x] a turn runs tools, speaks progress and final text, and keeps history append-only
- [x] 1-hour cache writes cost 2x input, 5-minute writes 1.25x
- [x] invalid tool input goes back to Claude without running the tool
- [x] Haiku skips betas it doesn't support, and a refusal gets a polite reply
- [x] stopping mid-turn answers every pending tool call so the conversation stays valid
- [x] only one job starts per response; other tools still run
- [x] a research that failed isn't run again in the same turn, and repeating it ends the turn
- [x] after a stop, a call that failed earlier in the turn is asked of the game again
- [x] asked to bring more ore than is mined by hand, a refused mine runs give instead
- [x] any call that failed isn't run again in the same turn
- [x] steps are validated against the schema of each step's tool
- [x] a conversation left with unanswered tool calls is repaired on load by appending
- [x] thinking saved under an older system prompt is removed once; the conversation is kept
- [x] a local model gets a plain request, no cost and no raw thinking in the chat
- [x] a local model's turn ends once a job starts, so the next job doesn't replace it
- [x] a local model that only announces an action is reminded once to call the tool
- [x] a local model that asks its owner something isn't nudged to act; one that only announces is
- [x] a local model that says it handed items over without calling give is reminded to give them
- [x] a local model claiming more than its give handed over is told the real number; thanks aren't nudged
- [x] the humor setting adds a personality to the system prompt, for Claude and local models
- [x] a local model that made the items another way is reminded to hand them over, turns later
- [x] 'I still don't have them' keeps an unfinished give request open; a new request closes it
- [x] a local model's repeated lines are kept once; saying it'll wait after setting a reminder isn't nudged
- [x] a local model that answers a request with chat only is told to start it; chat isn't
- [x] a local model saying 'Following you.' is nudged, and a bare tool name as the reply is run as that tool
- [x] after a goal starts (ACTIVE), a local model's 'I'll' reply ends the turn; status or BLOCKED still nudges
- [x] a local model claiming it filled a chest without calling insert is told to insert
- [x] 'I’ll' with a curly apostrophe counts as announcing, and 'keep filling it' counts as a request
- [x] without cheats a local model isn't offered them, and a call to one is refused
- [x] a local model is sent the turns since its owner's last two requests, without earlier talk-only replies
- [x] reasoning a local model returns as reply text is left out of the chat and the history
- [x] a reply cut off before any text or tool call is reported instead of ending silently
- [x] recentTurns keeps the newest whole turns that fit, and always the current one
- [x] a 16K local context with thinking on (no room left by the estimate) still finishes a turn with a tool call
- [x] the same successful call over and over (observe, observe...) is refused after two, and the turn ends
- [x] the same tool failing the same way three times ends that line, whatever its arguments
- [x] an owner's correction keeps the last reply the owner saw, and only that one
- [x] a local model that says it will let the running job finish isn't nudged to act
- [x] a running job and a reply that lets it finish suppress the request reminder too
- [x] the last reply is sent again as a bounded excerpt even when the budget cut its turn, without older tool traffic

### cheats-effort.test.ts (9, ported 9) -> engineer-core tests/effort.rs

- [x] Claude API models: cheats off by default, per model when set, and offered only while the map allows them
- [x] a cheat tool is refused unless it's allowed and the latest request is the owner's (runner and agent checks, any backend)
- [x] a profile with cheats off tells the mod so (the poll's cheats flag follows the active profile)
- [x] a local or OpenAI-compatible profile's own cheats setting still decides, and the profile setting can override
- [x] a coding CLI: the cheat tools are on the MCP server only in turns where they're allowed, and the lock-down treats them as game tools
- [x] cheats and effort are validated on every stored profile kind
- [x] OpenAI-compatible: reasoning_effort is sent only when set
- [x] coding CLIs: effort goes to the flag each has, and only when set
- [x] a CLI profile's effort and cheats reach its driver and agent settings

### cli-profiles.test.ts (12, ported 12) -> engineer-core tests/profiles.rs (checks) + tests/cli_profiles.rs

- [x] coding CLIs are profiles: named, labelled without addresses, active by name, no Claude listed without a key
- [x] a CLI profile's backend has a driver, no key and plain settings; the program must exist and OpenCode needs a model
- [x] cheats are never offered to a CLI backend, whatever the map allows
- [x] profile checks: names, backends and models of CLI profiles
- [x] switching to a CLI saves only its name (the API settings stay for switching back) and the app starts without any API key
- [x] a hand-edited, invalid CLI profile is left out with a warning and never silently dropped by a save
- [x] a coding CLI's automatic turns are limited per owner message, with no cost shown
- [x] a CLI's failure text never reaches the game's chat: a fixed message there, the redacted excerpt in the app's log
- [x] machine-wide settings of a CLI (its administrator's policy) are reported at activation
- [x] a CLI profile is refused when its version is too old or the machine has policy files, unless allowed
- [x] OpenCode through a local server: validated profile, the key from the credential store only for the same address
- [x] a rate-limited free OpenCode model is said plainly in the game, other failures with a fixed message

### cli.test.ts (36, ported 36) -> engineer-core tests/cli.rs + tests/cli_exit.rs (fake CLI: tests/support/fake_cli.rs); real CLIs opt-in in tests/cli_real.rs

- [x] MCP: a missing, wrong or revoked token is refused; a foreign Origin or path is not served
- [x] MCP: lists exactly the leased tools and runs a call through the lease
- [x] MCP: a failing tool is an error result, not a crashed server
- [x] Claude Code is started with no built-in tools, only our MCP config, no settings files and the game server allowed
- [x] a resumed Claude Code run names its session; Codex and OpenCode too
- [x] Codex is started with the user's config ignored, a read-only sandbox, no approvals and its shell and other tools off
- [x] OpenCode gets a static config (nothing from the game), an agent file read as text, the prompt on stdin, a private home
- [x] OpenCode with a local server: the config holds only the address and model id; the key travels in an environment variable
- [x] the CLI's environment is an allowlist plus a private home: nothing else of the owner's gets through
- [x] only the CLI's login is linked into its private home, and a refreshed token goes back to the real file
- [x] a run's home is private: the CLI's HOME and XDG variables point into it, with nothing but the login linked
- [x] redact: tokens, bearer values and the owner's home are removed and the text is bounded
- [x] stale run directories of dead apps are removed (links not followed); live apps' and unmarked ones stay
- [x] stream parsing: Claude Code
- [x] stream parsing: Codex
- [x] stream parsing: OpenCode
- [x] a run: the tool call reaches the game, words become progress then the reply, nothing is left behind
- [x] a run: the run directory is 0700 and holds only the CLI's own per-run files; the conversation's folders are 0700
- [x] Stop kills the CLI and the helper it started, and a revoked lease serves nothing
- [x] the app exiting kills the CLI's whole group (killAll, as the exit hooks do)
- [x] the app being killed outright (no handler can run) still ends the CLI: the watchdog
- [x] a CLI that uses a tool of its own is stopped and the run fails
- [x] a CLI whose own account of its tools has anything but the game's is an alarm: stopped, the run fails
- [x] a CLI that fails says why, with a pointer to its login when that's the problem
- [x] a run that takes too long is stopped
- [x] a resume the CLI can't find starts over once, with the summary
- [x] the agent: a CLI turn's tool call goes through the game hook, the session is kept per conversation and resumed after a restart
- [x] the agent: a CLI starting its first session after a switch is told the earlier conversation as a summary
- [x] the agent: tools are checked like a model's calls (bad input refused, one job per turn, cheats never offered)
- [x] the agent: messages that arrive during a CLI turn ride along with the next tool result
- [x] a conversation's private home is kept between turns, so the CLI's own session really resumes (no restart), and is deleted with the conversation
- [x] the agent: clearing the chat deletes the CLI's homes
- [x] a CLI isn't started in or under a folder with project configuration or instructions (the owner's own home counts only for its files)
- [x] a run refuses to start under project configuration
- [x] version policy: tested majors accepted, newer warned, older or unreadable refused
- [x] resolveCli: absolute path and version from the program itself; administrator policy refuses unless allowed

### config.test.ts (31, ported 28) -> engineer-core tests/config.rs

- [x] every credential in an old config.json moves to the store, inactive backends' too
- [x] a local key with no url in the file is bound to the default address
- [x] an unmappable slot keeps the original file, and a later save never strips what wasn't moved
- [x] a mismatch on one slot undoes the others and keeps the file; setup still keeps unmoved plaintext
- [x] an unavailable store: a warning, the private 0600 file, the store again later
- [x] AI_ENGINEER_NO_KEYRING=1 never touches the OS store
- [x] on Windows an unavailable store keeps the original file
- [x] a failed rewrite undoes the store writes and keeps the original; the next start finishes
- [x] read-only loading writes nothing, creates no folder and reads only what it asks for
- [x] only the active backend and RCON are read at start; others when needed
- [x] variables only for the endpoint they're authorized for; a removed key stays removed
- [x] a locked or silent store never turns a saved credential into none
- [x] a store that disagrees with credentials.json is a conflict; a malformed file is an error
- [x] Claude without any key still asks for setup
- [x] after a lenient setup, an unreadable active key or RCON password stops the start
- [x] addresses are redacted in messages and rejected in setup when they carry credentials
- [x] a CredentialError carries no settings or credentials, however it's printed
- [ ] an uncaught CredentialError prints no credential
- [ ] eval:planets reports a missing key without printing any credential
- [x] setup's key question never shows the key: Enter keeps, - removes, text replaces
- [x] what Enter keeps; Enter never carries a key or a variable to a new address
- [x] saves keep, replace and remove keys under new generations; config.json stays secret-free
- [x] a failed save after an address change leaves the old settings and secrets untouched
- [x] a timed-out write that landed anyway never replaces the credential in use
- [x] config.json in place but not confirmed on disk: committed, and the old generation is kept
- [x] a declined fallback or a mismatch fails the save and changes nothing
- [x] the plaintext fallback by consent: 0600 file, and a failed save removes it again
- [x] a variable declined for one address never stands in for that address's saved key
- [x] setup aborts without writing when the current config.json can't be read
- [x] a generation name that existed before the save is neither rolled back nor deleted
- [ ] addresses are redacted in setup prompts and eval:planets output

### credentials.test.ts (11, ported 10) -> engineer-core tests/credentials.rs

- [x] names are per install, backend, endpoint and generation
- [x] a stored credential reads back; a missing one is none, not an error
- [x] order: OS store, then the environment (when allowed), then credentials.json
- [x] a store that disagrees with credentials.json is a conflict, not the store's value
- [x] credentials.json: a different value is a conflict, and only a missing file is empty
- [x] a throwing store is reported, and falls through to env and file
- [x] a read-back mismatch is reported
- [x] a store that never answers is bounded: reported, then not called again
- [x] a write that times out is aborted and never retried
- [ ] the store helper gets only what the credential service needs from the environment
- [x] writePrivate writes everything, and tells 'not replaced' from 'replaced but maybe not durable'

### detect.test.ts (20, ported 20) -> engineer-core tests/catalog.rs (saved settings) + tests/detect.rs (detection)

- [x] model lists are read from /v1/models, and codex's catalog from its JSON
- [x] nothing detected: just the saved models, grouped under their providers, in a stable order
- [x] a Claude key lists the Claude models under Claude API
- [x] detected CLIs and their models appear unsaved, named as saving them would; saved ones aren't doubled
- [x] OpenCode also offers the configured local server's models, through its local provider
- [x] a server's unsaved model takes the settings and key binding of its server; two servers are told apart
- [x] nothing the game gets holds an address or key
- [x] pick: a name, a provider alone, a provider and model, and the ways it fails
- [x] listing: grouped, the active and pending marked, unavailable CLIs and missing keys explained
- [x] choosing an unsaved coding CLI model saves its profile; the name stays on the next look
- [x] choosing an unsaved server model saves a profile on that server's settings, with its key read then
- [x] a model whose key isn't available says to set it with --setup, and nothing is prompted
- [x] detect: version-gated CLIs, their model lists, servers with keys; failures are just absent
- [x] detect: an old CLI is refused with why, a missing one is absent, a server without a key isn't asked
- [x] the catalog never waits: a slow look leaves the cache as it was, runs once at a time, and is due again after the TTL
- [x] raw ids that hold an address or a token are kept app-side: the game gets an opaque key and label, names are made from it
- [x] only profiles config.json would accept are advertised; allowManagedPolicy is never added
- [x] a CLI under an administrator's policy isn't offered for detected models even when a saved profile allowed it
- [x] model discovery needs a --version that succeeded, and a key is never sent across a redirect
- [x] the published catalog is bounded per provider and in all, keeps the active and pending models, and says what's left out

### handoff-safety.test.ts (7, ported 7) -> engineer-core tests/handoff.rs

- [x] an untagged history is checked block by block, never assumed to be the destination's
- [x] tool calls must pair exactly: orphans, duplicates and foreign ids are summarized
- [x] requests come only from the app's own message boundaries, never quoted text
- [x] finished jobs come only from the game's event data, bounded: names only, the newest dozen shown
- [x] Claude reuse needs tool results first in their message
- [x] an old file's ambiguous request attribution is left out, never invented
- [x] warm-up only for a model on this computer's server, never a keyed OpenAI-compatible API

### handoff.test.ts (7, ported 7) -> engineer-core tests/handoff.rs

- [x] a compatible history is reused as it is: Claude to Claude, local to OpenAI-compatible
- [x] Claude to local to Claude: each switch hands over a bounded summary, never reasoning, payloads or calls
- [x] legacy files: a bare array and an untagged file count as the backend in use
- [x] switching back and forth and restarting gives the same summary; nothing is summarized twice
- [x] a pending tool call is answered before a switch and never shows in a summary
- [x] clear, then switch: nothing is handed over
- [x] the summary is deterministic and fits a small local model's share of its context

### instance.test.ts (2, ported 2) -> engineer-core tests/instance.rs (+ interop.rs vs Bun)

- [x] a second copy of the app sees the first one
- [x] a port held by some other program doesn't count as another copy

### mod-settings.test.ts (3, ported 3) -> engineer-core tests/mod_settings.rs (src/modsettings.rs)

- [x] mod-settings.dat: header, startup settings by name, empty runtime sections
- [x] mod-settings.dat: long strings get a 32-bit length
- [x] mod-settings.dat: a bad version throws

### model-picker.test.ts (6, ported 6) -> engineer-core tests/runner_more.rs

- [x] the models are published after the first poll, once, and again when the mod lost them
- [x] a model chosen in game is taken once by id, acknowledged, switched at the boundary and never shown to the model
- [x] an unknown name is acknowledged and dropped; a failed publish is tried again
- [x] a request taken during a turn waits for it, shown as pending
- [x] an in-game choice is dropped when the app is paired again; the terminal's survives
- [x] an active name that isn't listed is left out of what's published

### openai.test.ts (5, ported 5) -> engineer-core tests/openai.rs (scripted local HTTP server)

- [x] Anthropic messages become Chat Completions messages, tool results right after their call
- [x] a Chat Completions reply becomes an Anthropic message
- [x] requests go to /chat/completions with the key, and HTTP errors are API errors
- [x] an agent on an OpenAI-compatible API runs tools and counts as paid only with a key
- [x] an unreachable server is a connection error, and the owner is told which address to check

### profiles-safety.test.ts (5, ported 5) -> engineer-core tests/profiles.rs

- [x] a key still only in config.json is never dropped by moving its block to another address
- [x] unusable profiles are left out with a warning, never silently, and config.json keeps them until fixed
- [x] valid profiles are saved field by field; one that's invalid in memory fails the save instead of vanishing
- [x] generated names fit the 64-character limit, collision suffix included, and survive a save
- [x] a model id that is a path or an address never shows its host in a name or label

### profiles.test.ts (9, ported 9) -> engineer-core tests/catalog.rs

- [x] the legacy selection is a profile and stays active; Claude models are listed when keyed
- [x] no Claude key: no Claude profiles, and Claude can't be built without one
- [x] the same model name on two backends, and on two servers, gets unique names that stay
- [x] the public projection is the name and label only
- [x] each backend gets its adapter, with paid/free, context, effort and cheats
- [x] an inactive profile's key is read only when it's prepared; a keyed one never runs keyless
- [x] a keyless local server needs no credential
- [x] switching saves the active profile without secrets; the old model keeps its own key binding
- [x] setup adds a model on a new server without dropping the old one or its key

### protocol.test.ts (3, ported 3) -> engineer-core tests/mod_settings.rs

- [x] a mod with the same protocol is accepted
- [x] a mod with an older or newer protocol names the side to update
- [x] a mod without a protocol (from before protocol versions) is told to update

### resume.test.ts (3, ported 3) -> engineer-core tests/runner_more.rs

- [x] a request cut off before its first response is resumed once on reconnect, without appending it again
- [x] a resumed turn cut off again is never resumed a second time
- [x] a Stop or a clear drops the marker: nothing is resumed

### runner-final.test.ts (5, ported 5) -> engineer-core tests/runner_more.rs

- [x] a turn whose first status write fails keeps its request queued with the cursor
- [x] a Stop still drops a turn's unappended work
- [x] a state write failing after the turn started aborts and drains it: no tool runs unwatched
- [x] the latest speaker's authority survives a restart; unknown means no cheats
- [x] old inputs with more than one speaker label or current-request marker are left out

### runner-state.test.ts (4, ported 4) -> engineer-core tests/runner_more.rs

- [x] a first poll that fails saves nothing over the stored state
- [x] a message taken in a switch's tick survives a disconnect before the next poll
- [x] finished jobs reach the summary from the game's event data, not from the prompt text
- [x] a switch writes the conversation once: a failed write leaves the file as it was

### runner.test.ts (35, ported 35) -> engineer-core tests/runner.rs

- [x] old history is skipped; an owner message starts a turn with the current view
- [x] a local model is free: the status shows no cost
- [x] job events wake the AI, but only a limited number of times per owner message
- [x] a restarted app carries on with recent events and skips stale ones
- [x] event turns that just start the next step stay out of the game chat; running out of turns is announced once
- [x] stop aborts the running turn
- [x] clearing the chat stops the turn and starts a new conversation
- [x] keep-busy mode: turning it on or off costs no turn; the AI is told on the next one
- [x] a local model's automatic turns aren't limited (it's free): it keeps going until told to stop
- [x] finished research waits for the next turn; the owner dying wakes the engineer
- [x] other players' messages are labelled, and cheats only run on the owner's requests
- [x] cheat tools are offered only while both the app's settings and the map's setting allow them
- [x] with keep-busy off, a local model told only hello is reminded to just reply and can't start work
- [x] keep-busy mode: a local model isn't woken when there's nothing to do (it would improvise)
- [x] keep-busy off Nauvis: needing the owner wakes the AI once by its event, never by idle nudges
- [x] keep-busy mode: automatic turns aren't limited
- [x] keep-busy mode: once the build order is done, nothing running wakes the AI, waiting longer while wake-ups start nothing
- [x] the build order's new log lines are printed in the terminal, not old ones
- [x] terminal lines the chat window doesn't already show go to it too
- [x] crafting finishing during a job waits for the job; routine events skip the automatic look around
- [x] a reminder wakes the AI saying the timer is done, with the note and a fresh look around
- [x] polls tell the mod while a turn runs, so the build order waits for it
- [x] the estimated cost is added up and shown in the status
- [x] the engineer's name is told once on the next turn, and again after a rename, without starting a turn
- [x] the mod's own corpse trips don't wake the AI; they ride along with the next turn
- [x] the world's notes are in the system prompt, and follow the engineer to another planet
- [x] off Nauvis the request carries no Nauvis playbook; on Nauvis the pack has it
- [x] research keeps the world notes; a new status is a [World] line once per change, on the first turn and after a new chat
- [x] a restarted app tells the world's status again only when it changed meanwhile
- [x] a model sent plain requests (local or OpenAI-compatible) with little room drops the tips first, last ones first; the brief stays
- [x] new world notes found during a turn wait for it to end; the turn's prompt and thinking are kept
- [x] a failed world fetch is tried again on the next poll, and its status still told
- [x] a stop before the turn's first request doesn't lose the [World] line; an emptied status is noted, not told
- [x] seeded from the connect-time world op, the first poll doesn't ask again
- [x] a turn's player messages come last, the owner's latest (else the latest) marked as the current request

### setup.test.ts (2, ported 2) -> engineer-core tests/setup.rs (RCON ini) + tests/tools.rs (validation)

- [x] RCON settings are added to Factorio's config.ini without touching other lines
- [x] tool input validation

### switch-safety.test.ts (7, ported 7) -> engineer-core tests/switch.rs

- [x] shutdown aborts and drains the old turn, applies a clear it already took, and ticks no more
- [x] shutdown without a clear: the aborted turn's late reply never lands in the history
- [x] a turn stays running until its last status write has finished
- [x] a handoff that can't be written keeps the old model, history and settings
- [x] a profile that can't be saved after the handoff: the agent and its history are rolled back
- [x] a newer request while the key is read wins; no turn runs on the superseded model
- [x] a Stop that arrives while switching is handled before any work starts

### switch.test.ts (7, ported 7) -> engineer-core tests/switch.rs

- [x] two switches asked during a held turn, plus a guest's message: the turn ends on the old model, then only the latest applies
- [x] an idle switch makes no model call; a local model gets its warm-up hook
- [x] a switch that can't be prepared or saved keeps the old model
- [x] a clear before the switch: the new model starts fresh; a stop: the switch still applies, no turn starts
- [x] after a reconnect the new runner and agent carry on with the switched model and its handoff
- [x] cheats: no work starts in the switching tick; the next poll tells the mod before any tool call
- [x] paid limits follow the model: a free one is woken by events, Claude pauses once out of automatic turns

### tips.test.ts (10, ported 10) -> engineer-core tests/tips.rs

- [x] the tips reply: a JSON line, then title \\x1f text per tip, separated by \\x1e (texts keep newlines and quotes)
- [x] no tips, errors and a wrong count
- [x] ids without texts, and the mod's marker when printing them failed, are errors
- [x] rich text becomes plain names; colors, fonts and placeholders go
- [x] images: prototype refs keep their name, utility sprites and files go
- [x] a tooltip tag keeps its text
- [x] a long text is cut at a sentence end past half the cap, else at a word
- [x] caps: each tip within 400, all within 1,200, indented tips dropped first
- [x] a tip whose title alone fills the cap is dropped; titles count toward it
- [x] a tag's name is dropped when the words right after it already say it

### tools.test.ts (3, ported 3) -> engineer-core tests/tools.rs (catalog from tests/fixtures/tools.json)

- [x] the tools sent to the model are the same bytes whatever order the mod's JSON keys come in
- [x] a queued task's arguments are checked against the tool it will run
- [x] job and cheat flags come from the mod's catalog
