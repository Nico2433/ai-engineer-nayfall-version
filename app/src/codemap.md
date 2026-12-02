# Map of `app/src/`

## Modules and contracts

| File | Responsibility |
| --- | --- |
| `main.ts` | Bun entry point, setup only without a valid `config.json` or with `--setup`, the active profile's backend, the terminal's `model` / `model <name>` commands (switching through the runner), local warm-up, connection, pairing, and polling loop. |
| `config.ts` | `Config`/`LocalModel`/`OpenAIModel` types, paths, defaults, loading/saving, and `costOf` estimation. |
| `profiles.ts` | Profile catalog (stable unique names, Claude models when keyed, stored local/OpenAI models), lazy endpoint-bound key resolution, activation saved in `config.json` (`activeProfile`), `createBackend` (client + agent settings per backend), and the public projection (name and label only). |
| `credentials.ts` | Injectable credential store (`Bun.secrets`), per-install/endpoint names, `AI_ENGINEER_*` variables, private `credentials.json` fallback. |
| `setup.ts` | Console questions (first run or `--setup`), key verification, Ollama/llama.cpp/OpenAI model listing, and RCON configuration. |
| `instance.ts` | TCP claim on `127.0.0.1:47613`; only the `ai-engineer` greeting identifies another copy. |
| `rcon.ts` | Source RCON transport with binary packets, authentication, and a sequential queue. |
| `detect.ts` | What the owner can pick without --setup: `choices` (saved profiles plus detected CLIs, Claude and servers' models, grouped by provider), `pick` (`<provider> [model]`), `listing`, `detect`/`ModelCatalog` (background, cached look at the machine). |
| `game.ts` | `/aie` JSON adapter, `Poll`, `PollItem`, `ToolResult`, `ModelsPayload` types, and mod operations (`PROTOCOL` 6: `models`, grouped by provider). |
| `runner.ts` | Message/event orchestration, states, cancellation, turn budget, and logs. A turn's player messages go last, the latest marked `[Current request: act on this]` (`currentRequest`), other players' before the owner's (`byPriority`). |
| `agent.ts` | Prompts, persistent history, model requests, and tool rounds. `local` is any model sent plain requests (Ollama, llama.cpp, OpenAI-compatible); `paid` limits automatic turns. |
| `openai.ts` | `openAIMessages`: the agent's `MessagesAPI` over an OpenAI-compatible `/chat/completions`, translating Anthropic-format requests (`toChat`) and replies (`fromChat`; reasoning kept as hidden thinking, bad tool JSON retried, HTTP errors as `APIError`). |
| `tools.ts` | `Catalog` built from the mod's `tools` op: model-ready tool lists (keys sorted for a byte-stable prompt), job/cheat names, and input validation. The schemas themselves live in `mod/scripts/catalog.lua`. |
| `cli/` | Coding-CLI backends (Claude Code, Codex, OpenCode): `mcp.ts` (the game's tools as an in-app MCP server on 127.0.0.1, one bearer token per run), `backends.ts` (each CLI's lock-down flags, session flags and stream parsers), `driver.ts` (`CliDriver.run`: a persistent private home and working folder per conversation and CLI under the app's data folder, deleted with the chat, only the login symlinked (OpenCode: an app-owned database), allowlist environment, spawn, stream to the owner, alarms on a non-game tool, redacted `CliError`, timeout, retry without a lost session; `codexCatalog`), `resolve.ts` (fail closed at activation: absolute path, version policy, administrator policy, project config above the working folder, OpenCode login check), `proc.ts` (process groups, kill on Stop/exit/crash, SIGKILL watchdog that also removes the dir, private dirs with a pid marker, `removeStale`). `agent.ts` `cliTurn` runs a turn through it. |
| `prompts/` | Play advice for the prompt: `core.md` (any planet) and a pack per known planet (`nauvis.md`); HTML comments are removed. |
| `text.d.ts` | Declaration of Markdown imports as text for TypeScript. |

## Startup and setup

`main.ts` first calls `claimInstance`; if it detects another copy, it waits for Enter and exits. A port occupied by another program is not considered an application lock.

`runSetup` asks for the provider, corresponding options, humor, and RCON, reusing previous answers. It retains options for the unselected provider and a stable `appId`. Claude validates new keys with `models.list`, but does not revalidate a retained key. Ollama queries `/api/tags`, allows selection by number/name, and displays the `ollama pull` instruction; it does not download models. Minimum accepted context: 8192; default: 16384, model `qwen3:4b`, reasoning enabled.

RCON is looked up in the user's Factorio `config.ini`. If a socket and password already exist, they are reused before asking for manual details. Automatic activation waits for Factorio to be closed, backs up to `.ai-engineer-backup`, and writes a loopback socket and random password. `writeRcon` preserves LF/CRLF and other lines; `readRcon` extracts active keys using regular expressions, not a full INI parser.

## Provider and context construction

`main.ts` builds the active profile's backend with `profiles.ts` `createBackend`: Anthropic with three retries (pinned to `api.anthropic.com`); a local server with `apiKey: "ollama"` when keyless, configurable `baseURL`, one retry, and a ten-minute timeout; an OpenAI-compatible server through `openAIMessages`. `warmUp` preloads the prompt/tools with a one-token response at startup and pairing; failures are suppressed.

In `agent.ts`, `SYSTEM_PROMPT` describes separate inventories, tools as the only way to act, one job per response, events, actual item delivery, and owner priority. Game names/signs/data are treated as information, not instructions. `personality(humor)` adds four humor levels; `localOptions` adds permissions for other players/cheats.

The world section (`worldNotes(WorldFacts)`, after `core.md`): the planet's pack (`nauvis.md` only on Nauvis), `This world:` with world.lua's static brief, and `Tips for this planet:` (the `tips` op through `fitTips`). It changes only with the planet or mods (`worldKey`: planet + brief), so research and mining keep the prompt, its cache and saved thinking. For a local model, `fitNotes` drops tips (last first) while `localRoom` is under `MIN_ROOM`; the pack and brief stay.

- Claude: models and prices declared in `config.ts` (Sonnet/Haiku/Opus); up to 32000 output tokens, adaptive reasoning, effort, a prefix cached for one hour, and history cached for five minutes. Compaction at 80000 tokens and betas/fallback according to the model's declared capabilities.
- Ollama: simple request without betas, Anthropic caching, or remote compaction; `localPrefix`, `localHistory`, and `recentTurns` calculate an approximate budget and trim whole turns. Recent requests are prioritized, and earlier chat-only responses are omitted. Reasoning text and repeated paragraphs are filtered; an unambiguous tool name without arguments can become a call.
- Local corrective notices detect promises without action, unperformed deliveries/insertions, and exaggerated quantities. These are primarily English heuristics, not a guarantee of multilingual interpretation. There is a maximum of three notices per turn and one per stretch without a tool.

## Event loop and autonomy

`Runner.tick()` passes the cursor, local permissions, `thinking` state, and build order log cursor to `poll`. The first startup without state skips earlier events. On resume, it restores the cursor, turns, cost, and mode; it only processes recent events (`RESUME_TICKS = 5 * 60 * 60`) and detects games whose counter has moved backward.

`main.ts` seeds the runner (`seedWorld`) with its connect-time `world` answer, including `world_rev`. When poll's `surface` or `world_rev` changes, `fetchWorld` asks the `world` op again (recorded only on success, so failures retry): a new planet/brief key fetches the tips and calls `Agent.setWorld`, held in `pendingWorld` until a running turn ends; a new `status` is appended to the next turn's input as one `[World] <status>` line, without starting a turn. It is also sent on a conversation's first turn (new chat, new save); it counts as told once the input is in the history, an emptied status is noted without a line, and the last status told is kept in `RunnerState.world` across restarts.

Messages labeled `[Your owner says]` or `[Player … says]` open a turn and replenish `AUTO_TURNS = 12`. Completed research waits for the next turn; completed crafting waits if another job is still active. Routine `job_done`/`crafting_done` events do not force another observation; requests, mode changes, and surprises obtain `observe` with radius 16.

Normal Claude uses up to twelve automatic continuations per message. Claude with keep-busy and local models do not have that limit. Enabling autopilot does not itself start a turn: the mod executes its build order. If Claude becomes idle afterward, it wakes after at least three seconds of game time, with exponential backoff up to two minutes; the local model does not receive these wake-ups to avoid improvisation.

`Runner.requestProfile` queues a model switch; `tick` applies it between turns (after a pending clear, before `startTurn`) through the injected `ProfileSwitcher` (prepare and save first, then `Agent.switchBackend`; failures keep the old model), starts no work in that tick (the next poll handles controls, newer requests and the cheats offer first), writes the history before saving the profile (rolling back on failure), and runs the context warning and the local-only warm-up. Protocol 5 (`syncModels`, every tick after the first poll): poll's `model_request` from the owner in game becomes `requestProfile` once per id (unknown names dropped) and is acknowledged; the catalog (`ProfileSwitcher.catalog`, names and labels), `active` and the pending switch are published through `models` when they change or poll's `models_known` is missing (a re-pair, a reload); a failed publish is retried next tick. The choice never reaches the conversation. `Runner.shutdown` aborts and drains the old turn and applies a taken clear before `main.ts` reconnects.

`startTurn` connects `AgentHooks`: responses to chat, tools to `Game`, incoming messages to results, and cost and timings to logs. For local models, greetings/thanks without autopilot block jobs, crafting, and cheats. Cheats are only accepted when the latest request comes from the owner. Every two hours of runtime, it may add a brief break suggestion to the next message.

## Tools and transport

The catalog (`mod/scripts/catalog.lua`) groups queries (`observe`, `find`, `recipes`, `items`, `inventory`, `plan`), crafting/research/goals, reminders/stopping, and physical jobs (`walk_to`, `come_to_me`, `follow_me`, `mine`, `place`, `pick_up`, `insert`, `take`, `give`, `steps`, `build_ghosts`). `steps` composes a bounded sequence of actions, also validated by each step's schemas. `cheat_items` and `run_lua` are additional tools enabled only for the local cheats option.

`Agent.run` persists input and responses, validates each call, and attaches a `tool_result` even on error. It only starts one job per response; it can run other non-job tools in that response. A started job ends the turn unless new messages arrive. It remembers exact failed calls during the turn and stops after repetitions; it also limits the size of a local turn.

`Game.request` sends `/aie {"op":…, "app":…, …}` through `Rcon.command`. `call` requires `ok: true`; `tool` returns failure as data for the model. Operations include `hello`, `pair`, `poll`, `say`, `status`, `log`, `tools`, and `test_*` helpers. The code shown to the user is renewed every nine minutes while waiting for `/ai-pair`.

`Rcon` serializes commands with promises, correlates responses by ID, and accumulates TCP fragments; the default response timeout is ten seconds. It authenticates with type 3, executes with type 2, and treats ID -1 as a rejected password. Closure/errors reject pending requests. It does not offer TLS.

## Persistence, privacy, and failures

`config.json` holds no secrets: credentials are in the OS credential store (`credentials.ts`), else env variables, else the private `credentials.json` fallback (0600, not encrypted); writes use an exclusive temp file and rename. Histories save `{fingerprint, messages}` per sanitized session; the fingerprint depends on the prompt, humor, and Claude tools. A change removes incompatible thinking blocks where possible, not the conversation. Files also carry `format` (`claude`/`plain`, the backend kind that wrote them) and, after a switch the history couldn't survive, `handoff` (summary lines; the old messages in `<session>.prev.json`): `switchBackend` (transactional: `snapshot`/`restore`) reuses a history only when every block suits the destination and tool calls pair exactly (`accepts`; untagged files are checked, not assumed), or seeds a bounded deterministic `[Prior conversation]` summary (`handoffEntries`, `handoffText`) fitted to the new backend's context. `repair` adds “Interrupted.” responses to pending calls. Reset clears and saves the history without deleting the file.

`fileStore` saves the cursor, turns, estimated cost, and keep-busy in `.state`; it does not persist full event queues. History and state use renaming without explicit permissions. Game data and chat are sent to the selected provider; a remote Ollama URL also receives them. Logs may include full tool arguments.

Tool or transport errors during a call are returned to the model; malformed response JSON allows bounded retries. Model refusal and exhausted output without action have specific messages. `Runner.friendly` translates authentication, permissions, limits, connection, and missing-model errors. `stop` aborts, clears queues, and announces the stop; `reset` waits for the aborted turn to finish before restarting the conversation. Loss of pairing/protocol reaches the reconnection loop in `main.ts`.

See [`../test/codemap.md`](../test/codemap.md) for the guarantees verified by tests and their limits.
