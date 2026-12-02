# Rust port: test inventory (2026-12-02)

Counted with `bun test app` (Bun 1.4.5): **258 tests in 24 files, 0 failing**, 1458 `expect()` calls. The `64` in `app/test/codemap.md` is stale (seven files). `app/test/fakes.ts`, `fake-cli.ts` and `tool-catalog.ts` are helpers, not tests. Count of `test(` in files: 258 (no `describe`, no `test.each`).

Status of every row: **planned** (nothing ported yet). A Rust test keeps the TS test's name in snake_case so the mapping stays greppable.

## Unit/integration tests (`app/test/*.test.ts`)

| TS file | Tests | Rust target | Shared fixture / double |
| --- | ---: | --- | --- |
| `agent.test.ts` | 36 | engineer-core::agent (tests/agent_*.rs) | Scripted FakeApi; shared fixtures: provider request JSON goldens |
| `cheats-effort.test.ts` | 9 | engineer-core::profiles + agent | golden requests (reasoning_effort, --effort flags) |
| `cli-profiles.test.ts` | 12 | engineer-core::cli::profiles | unit |
| `cli.test.ts` | 36 | engineer-core::cli (driver, mcp, backends, proc) | fake-cli as a Rust test bin or shared script; MCP over axum |
| `config.test.ts` | 31 | engineer-core::config | shared fixtures: config.json files (Bun->Rust->Bun) |
| `credentials.test.ts` | 11 | engineer-core::credentials | keyring mock + sentinel interop (spike) |
| `handoff-safety.test.ts` | 7 | engineer-core::handoff | shared fixtures: history JSON files |
| `handoff.test.ts` | 7 | engineer-core::handoff | shared fixtures: history JSON files |
| `instance.test.ts` | 2 | engineer-core::instance | unit, loopback port 47613 greeting |
| `mod-settings.test.ts` | 3 | engineer-core::mod_settings | unit |
| `model-picker.test.ts` | 6 | engineer-core::runner (protocol 5) | FakeGame |
| `openai.test.ts` | 5 | engineer-core::openai | golden Chat Completions requests + SSE fixtures |
| `profiles-safety.test.ts` | 5 | engineer-core::profiles | unit |
| `profiles.test.ts` | 9 | engineer-core::profiles | unit |
| `protocol.test.ts` | 3 | engineer-core::game | FakeGame / RCON codec |
| `resume.test.ts` | 3 | engineer-core::runner | FakeGame + FakeApi |
| `runner-final.test.ts` | 5 | engineer-core::runner | FakeGame + FakeApi |
| `runner-state.test.ts` | 4 | engineer-core::runner | FakeGame + FakeApi |
| `runner.test.ts` | 35 | engineer-core::runner | FakeGame + FakeApi scripted traces |
| `setup.test.ts` | 2 | ai-engineer::setup | scripted stdin |
| `switch-safety.test.ts` | 7 | engineer-core::runner/agent switch | FakeGame + FakeApi |
| `switch.test.ts` | 7 | engineer-core::runner/agent switch | FakeGame + FakeApi |
| `tips.test.ts` | 10 | engineer-core::tips | unit |
| `tools.test.ts` | 3 | engineer-core::tools | shared fixture: tool catalog JSON from mod/scripts/catalog.lua |
| **Total** | **258** | | |

## Real-game harnesses (`scripts/*.ts`, need Factorio)

These test the Lua mod through the helper's RCON/Game layer. Planned: keep them in TS as the reference harnesses at first, and add a switch (`AI_ENGINEER_BIN`/`--rust`) so `smoke-app`, `test-cli` and the agent part of `test-game` drive the Rust binary; the mod-only ones (the rest) exercise `/aie` via `app/src/rcon` + `game` and need a Rust port (`engineer-core` RCON + Game client, exposed as a small `aie-test` bin or `cargo test --ignored`) only once the TS app is retired.

| Script | Alias | Rust plan |
| --- | --- | --- |
| `test-tasks.ts` | `test:tasks` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-corpse.ts` | `test:corpse` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-planets.ts` | `test:planets` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-planet-goals.ts` | `test:planet-goals` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-outposts.ts` | `test:outposts` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-fluid-lines.ts` | `test:fluid-lines` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-game.ts` | `test:game` | mod part stays TS; agent part (FakeAPI) becomes Rust golden traces |
| `smoke-app.ts` | `smoke:app` | drive the Rust binary (milestone 7 gate); same asserts |
| `test-autopilot.ts` | `test:autopilot` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-goals.ts` | `test:goals` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-pollution.ts` | `test:pollution` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-bus.ts` | `test:bus` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-bus-turned.ts` | `test:bus-turned` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-smelter.ts` | `test:smelter` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-layout-dir.ts` | `test:layout-dir` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-grow.ts` | `test:grow` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-route.ts` | `test:route` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-stash.ts` | `test:stash` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-order.ts` | `test:order` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-cli.ts` | `test:cli` | drive the Rust binary with fake/real CLIs (milestone 5 gate) |
| `test-lines.ts` | `(direct)` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-lines-race.ts` | `(direct)` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |
| `test-startup.ts` | `(direct)` | mod-side only; stays TS until Bun app is retired, then ported onto the Rust RCON client |

Not tests: `diag-*.ts` (save diagnostics), `install-*`, `package-*`, `factorio.ts`, `planets.ts`, `mod-settings.ts`.

The CLAUDE/codemaps figure of 275 is not reproducible: `bun test app` reports 258 today.

## Per-test mapping (name -> planned Rust test with the same snake_case name)


### agent.test.ts (36) -> engineer-core::agent (tests/agent_*.rs)

- a turn runs tools, speaks progress and final text, and keeps history append-only
- 1-hour cache writes cost 2x input, 5-minute writes 1.25x
- invalid tool input goes back to Claude without running the tool
- Haiku skips betas it doesn't support, and a refusal gets a polite reply
- stopping mid-turn answers every pending tool call so the conversation stays valid
- only one job starts per response; other tools still run
- a research that failed isn't run again in the same turn, and repeating it ends the turn
- after a stop, a call that failed earlier in the turn is asked of the game again
- asked to bring more ore than is mined by hand, a refused mine runs give instead
- any call that failed isn't run again in the same turn
- steps are validated against the schema of each step's tool
- a conversation left with unanswered tool calls is repaired on load by appending
- thinking saved under an older system prompt is removed once; the conversation is kept
- a local model gets a plain request, no cost and no raw thinking in the chat
- a local model's turn ends once a job starts, so the next job doesn't replace it
- a local model that only announces an action is reminded once to call the tool
- a local model that asks its owner something isn't nudged to act; one that only announces is
- a local model that says it handed items over without calling give is reminded to give them
- a local model claiming more than its give handed over is told the real number; thanks aren't nudged
- the humor setting adds a personality to the system prompt, for Claude and local models
- a local model that made the items another way is reminded to hand them over, turns later
- 'I still don't have them' keeps an unfinished give request open; a new request closes it
- a local model's repeated lines are kept once; saying it'll wait after setting a reminder isn't nudged
- a local model that answers a request with chat only is told to start it; chat isn't
- a local model saying 'Following you.' is nudged, and a bare tool name as the reply is run as that tool
- after a goal starts (ACTIVE), a local model's 'I'll' reply ends the turn; status or BLOCKED still nudges
- a local model claiming it filled a chest without calling insert is told to insert
- 'I’ll' with a curly apostrophe counts as announcing, and 'keep filling it' counts as a request
- without cheats a local model isn't offered them, and a call to one is refused
- a local model is sent the turns since its owner's last two requests, without earlier talk-only replies
- reasoning a local model returns as reply text is left out of the chat and the history
- a reply cut off before any text or tool call is reported instead of ending silently
- recentTurns keeps the newest whole turns that fit, and always the current one
- a 16K local context with thinking on (no room left by the estimate) still finishes a turn with a tool call
- the same successful call over and over (observe, observe...) is refused after two, and the turn ends
- the same tool failing the same way three times ends that line, whatever its arguments

### cheats-effort.test.ts (9) -> engineer-core::profiles + agent

- Claude API models: cheats off by default, per model when set, and offered only while the map allows them
- a cheat tool is refused unless it's allowed and the latest request is the owner's (runner and agent checks, any backend)
- a profile with cheats off tells the mod so (the poll's cheats flag follows the active profile)
- a local or OpenAI-compatible profile's own cheats setting still decides, and the profile setting can override
- a coding CLI: the cheat tools are on the MCP server only in turns where they're allowed, and the lock-down treats them as game tools
- cheats and effort are validated on every stored profile kind
- OpenAI-compatible: reasoning_effort is sent only when set
- coding CLIs: effort goes to the flag each has, and only when set
- a CLI profile's effort and cheats reach its driver and agent settings

### cli-profiles.test.ts (12) -> engineer-core::cli::profiles

- coding CLIs are profiles: named, labelled without addresses, active by name, no Claude listed without a key
- a CLI profile's backend has a driver, no key and plain settings; the program must exist and OpenCode needs a model
- cheats are never offered to a CLI backend, whatever the map allows
- profile checks: names, backends and models of CLI profiles
- switching to a CLI saves only its name (the API settings stay for switching back) and the app starts without any API key
- a hand-edited, invalid CLI profile is left out with a warning and never silently dropped by a save
- a coding CLI's automatic turns are limited per owner message, with no cost shown
- a CLI's failure text never reaches the game's chat: a fixed message there, the redacted excerpt in the app's log
- machine-wide settings of a CLI (its administrator's policy) are reported at activation
- a CLI profile is refused when its version is too old or the machine has policy files, unless allowed
- OpenCode through a local server: validated profile, the key from the credential store only for the same address
- a rate-limited free OpenCode model is said plainly in the game, other failures with a fixed message

### cli.test.ts (36) -> engineer-core::cli (driver, mcp, backends, proc)

- MCP: a missing, wrong or revoked token is refused; a foreign Origin or path is not served
- MCP: lists exactly the leased tools and runs a call through the lease
- MCP: a failing tool is an error result, not a crashed server
- Claude Code is started with no built-in tools, only our MCP config, no settings files and the game server allowed
- a resumed Claude Code run names its session; Codex and OpenCode too
- Codex is started with the user's config ignored, a read-only sandbox, no approvals and its shell and other tools off
- OpenCode gets a static config (nothing from the game), an agent file read as text, the prompt on stdin, a private home
- OpenCode with a local server: the config holds only the address and model id; the key travels in an environment variable
- the CLI's environment is an allowlist plus a private home: nothing else of the owner's gets through
- only the CLI's login is linked into its private home, and a refreshed token goes back to the real file
- a run's home is private: the CLI's HOME and XDG variables point into it, with nothing but the login linked
- redact: tokens, bearer values and the owner's home are removed and the text is bounded
- stale run directories of dead apps are removed (links not followed); live apps' and unmarked ones stay
- stream parsing: Claude Code
- stream parsing: Codex
- stream parsing: OpenCode
- a run: the tool call reaches the game, words become progress then the reply, nothing is left behind
- a run: the run directory is 0700 and holds only the CLI's own per-run files; the conversation's folders are 0700
- Stop kills the CLI and the helper it started, and a revoked lease serves nothing
- the app exiting kills the CLI's whole group (killAll, as the exit hooks do)
- the app being killed outright (no handler can run) still ends the CLI: the watchdog
- a CLI that uses a tool of its own is stopped and the run fails
- a CLI whose own account of its tools has anything but the game's is an alarm: stopped, the run fails
- a CLI that fails says why, with a pointer to its login when that's the problem
- a run that takes too long is stopped
- a resume the CLI can't find starts over once, with the summary
- the agent: a CLI turn's tool call goes through the game hook, the session is kept per conversation and resumed after a restart
- the agent: a CLI starting its first session after a switch is told the earlier conversation as a summary
- the agent: tools are checked like a model's calls (bad input refused, one job per turn, cheats never offered)
- the agent: messages that arrive during a CLI turn ride along with the next tool result
- a conversation's private home is kept between turns, so the CLI's own session really resumes (no restart), and is deleted with the conversation
- the agent: clearing the chat deletes the CLI's homes
- a CLI isn't started in or under a folder with project configuration or instructions (the owner's own home counts only for its files)
- a run refuses to start under project configuration
- version policy: tested majors accepted, newer warned, older or unreadable refused
- resolveCli: absolute path and version from the program itself; administrator policy refuses unless allowed

### config.test.ts (31) -> engineer-core::config

- every credential in an old config.json moves to the store, inactive backends' too
- a local key with no url in the file is bound to the default address
- an unmappable slot keeps the original file, and a later save never strips what wasn't moved
- a mismatch on one slot undoes the others and keeps the file; setup still keeps unmoved plaintext
- an unavailable store: a warning, the private 0600 file, the store again later
- AI_ENGINEER_NO_KEYRING=1 never touches the OS store
- on Windows an unavailable store keeps the original file
- a failed rewrite undoes the store writes and keeps the original; the next start finishes
- read-only loading writes nothing, creates no folder and reads only what it asks for
- only the active backend and RCON are read at start; others when needed
- variables only for the endpoint they're authorized for; a removed key stays removed
- a locked or silent store never turns a saved credential into none
- a store that disagrees with credentials.json is a conflict; a malformed file is an error
- Claude without any key still asks for setup
- after a lenient setup, an unreadable active key or RCON password stops the start
- addresses are redacted in messages and rejected in setup when they carry credentials
- a CredentialError carries no settings or credentials, however it's printed
- an uncaught CredentialError prints no credential
- eval:planets reports a missing key without printing any credential
- setup's key question never shows the key: Enter keeps, - removes, text replaces
- what Enter keeps; Enter never carries a key or a variable to a new address
- saves keep, replace and remove keys under new generations; config.json stays secret-free
- a failed save after an address change leaves the old settings and secrets untouched
- a timed-out write that landed anyway never replaces the credential in use
- config.json in place but not confirmed on disk: committed, and the old generation is kept
- a declined fallback or a mismatch fails the save and changes nothing
- the plaintext fallback by consent: 0600 file, and a failed save removes it again
- a variable declined for one address never stands in for that address's saved key
- setup aborts without writing when the current config.json can't be read
- a generation name that existed before the save is neither rolled back nor deleted
- addresses are redacted in setup prompts and eval:planets output

### credentials.test.ts (11) -> engineer-core::credentials

- names are per install, backend, endpoint and generation
- a stored credential reads back; a missing one is none, not an error
- order: OS store, then the environment (when allowed), then credentials.json
- a store that disagrees with credentials.json is a conflict, not the store's value
- credentials.json: a different value is a conflict, and only a missing file is empty
- a throwing store is reported, and falls through to env and file
- a read-back mismatch is reported
- a store that never answers is bounded: reported, then not called again
- a write that times out is aborted and never retried
- the store helper gets only what the credential service needs from the environment
- writePrivate writes everything, and tells 'not replaced' from 'replaced but maybe not durable'

### handoff-safety.test.ts (7) -> engineer-core::handoff

- an untagged history is checked block by block, never assumed to be the destination's
- tool calls must pair exactly: orphans, duplicates and foreign ids are summarized
- requests come only from the app's own message boundaries, never quoted text
- finished jobs come only from the game's event data, bounded: names only, the newest dozen shown
- Claude reuse needs tool results first in their message
- an old file's ambiguous request attribution is left out, never invented
- warm-up only for a model on this computer's server, never a keyed OpenAI-compatible API

### handoff.test.ts (7) -> engineer-core::handoff

- a compatible history is reused as it is: Claude to Claude, local to OpenAI-compatible
- Claude to local to Claude: each switch hands over a bounded summary, never reasoning, payloads or calls
- legacy files: a bare array and an untagged file count as the backend in use
- switching back and forth and restarting gives the same summary; nothing is summarized twice
- a pending tool call is answered before a switch and never shows in a summary
- clear, then switch: nothing is handed over
- the summary is deterministic and fits a small local model's share of its context

### instance.test.ts (2) -> engineer-core::instance

- a second copy of the app sees the first one
- a port held by some other program doesn't count as another copy

### mod-settings.test.ts (3) -> engineer-core::mod_settings

- mod-settings.dat: header, startup settings by name, empty runtime sections
- mod-settings.dat: long strings get a 32-bit length
- mod-settings.dat: a bad version throws

### model-picker.test.ts (6) -> engineer-core::runner (protocol 5)

- the models are published after the first poll, once, and again when the mod lost them
- a model chosen in game is taken once by id, acknowledged, switched at the boundary and never shown to the model
- an unknown name is acknowledged and dropped; a failed publish is tried again
- a request taken during a turn waits for it, shown as pending
- an in-game choice is dropped when the app is paired again; the terminal's survives
- an active name that isn't listed is left out of what's published

### openai.test.ts (5) -> engineer-core::openai

- Anthropic messages become Chat Completions messages, tool results right after their call
- a Chat Completions reply becomes an Anthropic message
- requests go to /chat/completions with the key, and HTTP errors are API errors
- an agent on an OpenAI-compatible API runs tools and counts as paid only with a key
- an unreachable server is a connection error, and the owner is told which address to check

### profiles-safety.test.ts (5) -> engineer-core::profiles

- a key still only in config.json is never dropped by moving its block to another address
- unusable profiles are left out with a warning, never silently, and config.json keeps them until fixed
- valid profiles are saved field by field; one that's invalid in memory fails the save instead of vanishing
- generated names fit the 64-character limit, collision suffix included, and survive a save
- a model id that is a path or an address never shows its host in a name or label

### profiles.test.ts (9) -> engineer-core::profiles

- the legacy selection is a profile and stays active; Claude models are listed when keyed
- no Claude key: no Claude profiles, and Claude can't be built without one
- the same model name on two backends, and on two servers, gets unique names that stay
- the public projection is the name and label only
- each backend gets its adapter, with paid/free, context, effort and cheats
- an inactive profile's key is read only when it's prepared; a keyed one never runs keyless
- a keyless local server needs no credential
- switching saves the active profile without secrets; the old model keeps its own key binding
- setup adds a model on a new server without dropping the old one or its key

### protocol.test.ts (3) -> engineer-core::game

- a mod with the same protocol is accepted
- a mod with an older or newer protocol names the side to update
- a mod without a protocol (from before protocol versions) is told to update

### resume.test.ts (3) -> engineer-core::runner

- a request cut off before its first response is resumed once on reconnect, without appending it again
- a resumed turn cut off again is never resumed a second time
- a Stop or a clear drops the marker: nothing is resumed

### runner-final.test.ts (5) -> engineer-core::runner

- a turn whose first status write fails keeps its request queued with the cursor
- a Stop still drops a turn's unappended work
- a state write failing after the turn started aborts and drains it: no tool runs unwatched
- the latest speaker's authority survives a restart; unknown means no cheats
- old inputs with more than one speaker label or current-request marker are left out

### runner-state.test.ts (4) -> engineer-core::runner

- a first poll that fails saves nothing over the stored state
- a message taken in a switch's tick survives a disconnect before the next poll
- finished jobs reach the summary from the game's event data, not from the prompt text
- a switch writes the conversation once: a failed write leaves the file as it was

### runner.test.ts (35) -> engineer-core::runner

- old history is skipped; an owner message starts a turn with the current view
- a local model is free: the status shows no cost
- job events wake the AI, but only a limited number of times per owner message
- a restarted app carries on with recent events and skips stale ones
- event turns that just start the next step stay out of the game chat; running out of turns is announced once
- stop aborts the running turn
- clearing the chat stops the turn and starts a new conversation
- keep-busy mode: turning it on or off costs no turn; the AI is told on the next one
- a local model's automatic turns aren't limited (it's free): it keeps going until told to stop
- finished research waits for the next turn; the owner dying wakes the engineer
- other players' messages are labelled, and cheats only run on the owner's requests
- cheat tools are offered only while both the app's settings and the map's setting allow them
- with keep-busy off, a local model told only hello is reminded to just reply and can't start work
- keep-busy mode: a local model isn't woken when there's nothing to do (it would improvise)
- keep-busy off Nauvis: needing the owner wakes the AI once by its event, never by idle nudges
- keep-busy mode: automatic turns aren't limited
- keep-busy mode: once the build order is done, nothing running wakes the AI, waiting longer while wake-ups start nothing
- the build order's new log lines are printed in the terminal, not old ones
- terminal lines the chat window doesn't already show go to it too
- crafting finishing during a job waits for the job; routine events skip the automatic look around
- a reminder wakes the AI saying the timer is done, with the note and a fresh look around
- polls tell the mod while a turn runs, so the build order waits for it
- the estimated cost is added up and shown in the status
- the engineer's name is told once on the next turn, and again after a rename, without starting a turn
- the mod's own corpse trips don't wake the AI; they ride along with the next turn
- the world's notes are in the system prompt, and follow the engineer to another planet
- off Nauvis the request carries no Nauvis playbook; on Nauvis the pack has it
- research keeps the world notes; a new status is a [World] line once per change, on the first turn and after a new chat
- a restarted app tells the world's status again only when it changed meanwhile
- a model sent plain requests (local or OpenAI-compatible) with little room drops the tips first, last ones first; the brief stays
- new world notes found during a turn wait for it to end; the turn's prompt and thinking are kept
- a failed world fetch is tried again on the next poll, and its status still told
- a stop before the turn's first request doesn't lose the [World] line; an emptied status is noted, not told
- seeded from the connect-time world op, the first poll doesn't ask again
- a turn's player messages come last, the owner's latest (else the latest) marked as the current request

### setup.test.ts (2) -> ai-engineer::setup

- RCON settings are added to Factorio's config.ini without touching other lines
- tool input validation

### switch-safety.test.ts (7) -> engineer-core::runner/agent switch

- shutdown aborts and drains the old turn, applies a clear it already took, and ticks no more
- shutdown without a clear: the aborted turn's late reply never lands in the history
- a turn stays running until its last status write has finished
- a handoff that can't be written keeps the old model, history and settings
- a profile that can't be saved after the handoff: the agent and its history are rolled back
- a newer request while the key is read wins; no turn runs on the superseded model
- a Stop that arrives while switching is handled before any work starts

### switch.test.ts (7) -> engineer-core::runner/agent switch

- two switches asked during a held turn, plus a guest's message: the turn ends on the old model, then only the latest applies
- an idle switch makes no model call; a local model gets its warm-up hook
- a switch that can't be prepared or saved keeps the old model
- a clear before the switch: the new model starts fresh; a stop: the switch still applies, no turn starts
- after a reconnect the new runner and agent carry on with the switched model and its handoff
- cheats: no work starts in the switching tick; the next poll tells the mod before any tool call
- paid limits follow the model: a free one is woken by events, Claude pauses once out of automatic turns

### tips.test.ts (10) -> engineer-core::tips

- the tips reply: a JSON line, then title \\x1f text per tip, separated by \\x1e (texts keep newlines and quotes)
- no tips, errors and a wrong count
- ids without texts, and the mod's marker when printing them failed, are errors
- rich text becomes plain names; colors, fonts and placeholders go
- images: prototype refs keep their name, utility sprites and files go
- a tooltip tag keeps its text
- a long text is cut at a sentence end past half the cap, else at a word
- caps: each tip within 400, all within 1,200, indented tips dropped first
- a tip whose title alone fills the cap is dropped; titles count toward it
- a tag's name is dropped when the words right after it already say it

### tools.test.ts (3) -> engineer-core::tools

- the tools sent to the model are the same bytes whatever order the mod's JSON keys come in
- a queued task's arguments are checked against the tool it will run
- job and cheat flags come from the mod's catalog
