# Map of `app/test/`

## Responsibility and execution

`bun:test` suite for the TypeScript controller, without requiring Anthropic, Ollama, or real Factorio. From the root, `bun run test` is equivalent to `bun test app`; `bun run typecheck` is a separate check, and `bun run check` combines both. In this revision, `bun run check` passed with Bun 1.4.5: 64 tests in seven files, with no failures.

## Test doubles and flow

`fakes.ts` provides:

- `FakeAPI`: replaces the minimal `MessagesAPI` contract from `agent.ts`. Each `stream()` records a copy of the request and consumes a scripted response; `finalMessage()` waits briefly, checks for abortion, and fails if responses are missing. It does not simulate the network or all SDK events.
- `text` and `call`: constructors for text and `tool_use` blocks.
- `FakeGame` also records each poll's cheats offer (`cheatsSent`).
- `FakeGame`: in-memory `PollItem` queue, sequence/ticks, busy/keep-busy/autopilot, build order log, and message/state/tool capture. Per-tool handlers allow delaying a call or customizing results; it responds with success by default. It records `thinking` to verify coordination with the mod.

Agent tests inject responses and hooks and check requests, effects, and history. Runner tests connect the real `Runner` and `Agent` with both doubles, advance through `tick()`, and await `idle()`. Several use temporary directories with cleanup in `finally`; persistence is tested without touching user configuration.

## Files and coverage

### `cheats-effort.test.ts`

- Cheats per profile on Claude/local/OpenAI-compatible/CLI backends (tools and prompt text only while the map allows them, the poll's flag, runner refusal for other players), the CLI lease's tool list following the turn, and cheat tools not being an alarm; effort reaching `reasoning_effort`, `--effort`, `model_reasoning_effort` and OpenCode's `#variant` only when set; profile validation.

### `cli.test.ts`, `cli-profiles.test.ts`, `fake-cli.ts`

- The MCP server (missing/wrong/revoked token, foreign Origin, tools listed = leased tools, a call reaching its handler), each CLI's flags (nothing from the user's config, token only as a variable name) and stream parsing.
- `CliDriver` against `fake-cli.ts` (a stand-in `claude` that talks MCP and prints stream-json): progress vs reply, 0700 private dir with only per-run files and an empty cwd, Stop and the app exiting killing the process group (and a helper it spawned), the watchdog after SIGKILL of the app, a CLI using its own tool stopped, failures with a login hint, timeout, resume retry.
- Through `Agent`: tool calls checked like a model's (one job per turn, validation), session ids persisted and resumed per conversation (cleared on a new chat), a handoff summary on a CLI's first session, mid-turn messages riding along.
- Fail closed and homes: versions, administrator policy refusal and `allowManagedPolicy`, project config above the working folder, a conversation's home kept between turns (real resume, `restarts` 0), deleted by clearing the chat, OpenCode with no login (free model, local-server provider block with the key only in the environment, rate limits said plainly).
- Isolation: allowlist environment and private home, login symlink written through to the real file and removal never following links, stale run dirs of dead pids, redaction, the watchdog removing the run dir, an init account with tools of its own as an alarm, a failure's text kept out of the game's chat.
- Profiles: listing, labels, no key needed (config loads without an API key while a CLI is active), `cliProfiles` validation and never silently dropped, cheats never offered, automatic-turn limit without a cost status.

### `agent.test.ts`

- Tool flow, progress notes, final response, and cumulative history.
- One-hour/five-minute cache costs, options unsupported by Haiku, and model refusal.
- Input and step validation before execution; abortion with results for pending calls.
- A single job per response, without preventing other tools; suppression of repeated failed calls.
- Replacement of excessive mining with `give` for a pending delivery.
- Repair of interrupted conversations and removal of incompatible thinking after a fingerprint change.
- Local requests without Anthropic extensions, zero cost, output/reasoning budgets, and hiding raw reasoning.
- Notices for promises without tools, requests answered only with chat, false insertions/deliveries, and incorrect delivery quantities.
- Tracking deliveries across multiple turns and distinguishing complaints, new requests, and thanks.
- Repetition removal, conversion of a textual name to a tool without arguments, and recognition of typographic apostrophes.
- Humor in both providers, rejection of disabled cheats, local history selection, and trimming by whole turns.
- Explicit message when output is exhausted before producing text or action.

### `handoff.test.ts`

- Compatible reuse (Claude to Claude, local to OpenAI-compatible); Claude to local to Claude summarized each time with no reasoning, payloads or calls, merged across switches.
- Legacy files (bare array, untagged), repeated switches and a restart giving the same summary, guest attribution, a pending call answered and never summarized, clear then switch, and the size bound for a small context.

### `profiles.test.ts`

- The legacy selection as the active profile; Claude models only with a key (bound, in memory or its variable; a removed key hides them).
- Unique, stable names for the same model on two backends and two servers; the exact public payload (name and label, no address or binding).
- The adapter per backend (Claude pinned, local with a dummy key when keyless, OpenAI translation) and its settings.
- Lazy key reads for inactive profiles, a missing keyed credential as an error, switching saved without secrets with bindings moving between profiles, and setup adding a model without dropping the old one's key.

### `switch-safety.test.ts`, `handoff-safety.test.ts`, `profiles-safety.test.ts`

- Review regressions: reconnect draining (no late reply, a taken clear kept, a turn busy until its status write ends), a handoff write or profile save failing with everything rolled back, a newer request or a Stop during a switch handled before any work.
- Untagged histories checked block by block, exact tool pairing (orphans, duplicates, foreign ids), requests only from trusted boundaries, bounded finished jobs, warm-up only for local servers.
- A plaintext key not moved yet never dropped by switching or setup, profile validation and field allowlist, model aliases without hosts.
- `runner-state.test.ts`: no state saved before the first poll, a switch tick's message surviving a disconnect, finished jobs only from event data, one conversation write per switch. `runner-final.test.ts`: a failed first status write keeping its request queued (a Stop still dropping it), a failed save after a turn started aborting and draining it, the latest speaker's authority across a restart, ambiguous old inputs left out. `resume.test.ts`: a turn cut off before its first response resumed once on reconnect without a second append, never twice, and not after a Stop or a clear. Profiles: warnings instead of silent drops, bindings checked against their address, names within 64 characters.

### `model-picker.test.ts`

- Protocol 5: models published once after the first poll and again when the mod lost them, with no address or key; an in-game request taken once per id, acknowledged, shown as pending and switched at the turn boundary (waiting for a running turn); an unknown name acknowledged and dropped; a failed publish retried. The model never sees the choice.

### `switch.test.ts`

- Two switch requests during a held turn plus a guest's message: the turn ends on the old model, only the latest switch applies, the new model gets the handoff.
- An idle switch makes no model call (warm-up hook, context warning); a failed prepare, a failed save or an unknown name keeps the old model.
- Clear before the switch (nothing handed over), stop during a pending switch, a reconnect carrying on with the switched model, cheats re-sent before the next tool call, and paid limits following the model.

### `runner.test.ts`

- Skipping history before the first poll, initial observation, and response to the owner.
- `AUTO_TURNS` budget, a single pause announcement, and no limit for local or keep-busy.
- Resuming with saved state, filtering old events, and clearing residual visual state.
- Stopping during a pending tool call; deferred reset that removes the previous conversation.
- Autopilot changes communicated on the next turn, without immediate model cost.
- Increasing backoff for idle Claude wake-ups; no waking local models without a task.
- Deferred research, owner death as a triggering event, and crafting that waits for the active job.
- Labeling other players and restricting cheats to owner requests.
- Blocking local jobs for greetings/thanks with autopilot off.
- Incremental build order logging and selective copying of diagnostics to the game window.
- Routine events without redundant observation, the `thinking` flag during turns, and cost summation/display; local does not show spending.

### `credentials.test.ts`, `config.test.ts`

With `MemoryStore` (in `fakes.ts`, never the real keyring) and a temporary `AI_ENGINEER_HOME`: store/env/file order, per-install and per-endpoint names, a throwing store reported (not "no key"), conflicts and read-back mismatches, 0600 files, a failed rename leaving the target. `loadConfig`'s migration of every slot (inactive backends and `rcon.password` included), an unavailable store (0600 `credentials.json`, a value-free warning, moved to the store later), a mismatch or conflict keeping the original file, a failed rewrite then a retry, read-only loading, a locked store throwing `CredentialError` for the active backend and only warning for an inactive one, setup's `askSecret` (keep/remove/replace, the key never in the question), and `saveConfig` keep/replace/remove/new address with config.json secret-free after every save and the plaintext fallback only by opt-in. Fault injection: a store that never answers (bounded, not called again, a timed-out write never retried), a failed save after an address change (old settings and keys intact, new entry undone), a declined fallback and a read-back mismatch failing the save, conflicting fallback-file values in migration and against a recovered store, a malformed fallback file, unmappable addresses and defaults, Windows keeping the original file, env bound to its endpoint and a removed key staying removed, env-only keys never stored, read-only loading touching only the local key and creating no folder, and sentinel credentials never appearing in a `CredentialError` (string, JSON, inspect, stack) nor in the stderr of an uncaught one or of `eval:planets`. Also: a timed-out write that landed anyway never replacing the credential in use (generations), config.json in place but not confirmed on disk (committed, old generation kept), a stopped migration's plaintext kept by later saves, variables authorized per endpoint (default or confirmed), `ensureUsable` after a lenient setup, URL redaction and rejection, full writes of large files. The store helper's child round trip is checked with a `ping` that touches no keyring and lists the variable names it got (none of the app's keys).

### `setup.test.ts`

Checks `writeRcon`/`readRcon`: key insertion, preservation of other lines and CRLF, reading active values, and rejection of a commented-out key. Checks `Catalog.validate`: required argument, integer, maximum radius, unknown argument, and nonexistent tool.

It does not run the interactive dialog, process checks, API key/Ollama queries, or modification of a real `config.ini`.

### `tool-catalog.ts`, `tools.test.ts`

`tool-catalog.ts` is a copy of the mod's tool catalog (`mod/scripts/catalog.lua`) as `TOOL_DEFS`, plus `CATALOG` (a `Catalog` built from it) that every `Agent` in the tests gets. `bun run test:game` fails if it differs from what the mod returns. `tools.test.ts` checks that the tools sent to the model are the same bytes whatever order the mod's JSON keys arrive in, the job/cheat flags, and that the flags and cheats never reach Claude.

### `protocol.test.ts`

The `hello` protocol check: same, older, newer and missing versions, through `FakeGame.hello()`.

### `openai.test.ts`

The Chat Completions translation both ways (tool results right after their call, reasoning, stop reasons, bad JSON), the URL, key and HTTP errors through a fake `fetch`, and a whole agent turn on it (tool call, result, reply; paid only with a key).

### `instance.test.ts`

Opens loopback sockets on random ports: a second claim detects the application's greeting, while an unrelated service responding with `hello` does not count as another copy. This is the exception to purely in-memory isolation: it requires available local ports.

## Limits and integration

There are no dedicated test files for TCP framing/authentication in `rcon.ts`, the `/aie` response parser in `game.ts`, startup/reconnection in `main.ts`, or the whole interactive setup (its key questions and `saveConfig` are tested). The doubles check controller behavior, not Lua execution, actual system permissions, model quality, or compatibility with external endpoints.

Tests with Factorio are in `../../scripts/` and have their own `test:*` commands in `../../package.json`; they are not part of this suite. To navigate the implementation, see [`../src/codemap.md`](../src/codemap.md).
