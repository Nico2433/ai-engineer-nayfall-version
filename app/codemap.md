# Map of `app/`

## Responsibility and boundaries

Bun/TypeScript console application that connects a character from the Factorio mod to Anthropic or a model served by Ollama. It does not implement the simulation, recipes, or game planner: it requests those operations from the mod through RCON.

- [`src/codemap.md`](src/codemap.md): startup, configuration, prompts, provider, turns, and protocol.
- [`test/codemap.md`](test/codemap.md): unit tests with scripted responses and a simulated game.
- `../package.json`: commands and the `@anthropic-ai/sdk` SDK dependency.

## Main flow

`src/main.ts` → single-instance enforcement → `runSetup(loadConfig())` → Anthropic client (remote or Ollama-compatible) → RCON connection → pairing → `Game` + `Agent` + `Runner`.

The application displays `/ai-pair <code>` to link the owner and advertises `/ai` for in-game conversation. The polling loop waits 500 ms between calls to `Runner.tick()`, which gathers messages and events, obtains observations when appropriate, and starts a turn. Tool requests go back to the mod as `/aie` with JSON. Starting a long-running job ends the turn; its completion or failure event can start another. The mod's autopilot can work without model calls.

## Configuration, provider, and privacy

`config.ts` saves `config.json` in the platform's user directory; `AI_ENGINEER_HOME` overrides it, and Linux also supports `XDG_CONFIG_HOME`. It retains the installation identifier, options for every provider and RCON's address, plus `credentials` (per slot, the endpoint its key is bound to, where it comes from: saved (with its generation id), an environment variable only, or removed). The API keys and the RCON password are in the OS credential store (`credentials.ts`, Bun.secrets in a child process with a 10 s limit; `AI_ENGINEER_NO_KEYRING=1` skips it), else `AI_ENGINEER_*` variables, else a private `credentials.json` (not encrypted; owner-only on Linux and macOS); older files' plaintext credentials are moved on start. Both files are written through an exclusive temporary file, fsync and rename, with mode `0600`. Setup saves as one transaction: on failure the old settings and keys stay.

Claude receives the prompt, tools, and history, including messages and game data incorporated into the context. Ollama defaults to `http://localhost:11434`, but its URL is configurable: “local” does not guarantee that the destination is on this machine. The context setting records what the user configured in Ollama; it does not automatically change that server.

Per-game histories are saved in `conversations/<session>.json` and the cursor and cost in `conversations/<session>.state`. These writes do not set explicit private permissions as the configuration does. The terminal and game window display messages, tools, arguments, and diagnostics; review that data before sharing logs. RCON uses unencrypted TCP in this client; automatic setup binds it to `127.0.0.1`.

## Repository commands

From the root: `bun run start` starts the application; `bun run typecheck` checks types; `bun run test` runs `bun test app`; `bun run check` combines both checks. `bun run build` compiles the executable, and `bun run build:all` delegates packaging to `scripts/package-app.ts`.

The `test:game`, `test:autopilot`, `test:goals`, and other `test:*` scripts in `package.json` belong to game integration, outside `app/test/`. Do not confuse them with the simulated suite.

## Failures and entry points

- Setup: remote authentication, Ollama model discovery, and optional modification of `config.ini` with a backup.
- Connection: retries RCON every 3 s; a rejected password terminates the process. A lost session closes RCON and retries after 2 s.
- Protocol: `Game` distinguishes a missing mod, non-JSON response, operation error, and tool failure.
- Turns: `Agent` validates arguments and prevents concurrent jobs/repeated failures; `Runner` presents provider errors and handles stop/reset.
- Persistence: unanswered tool calls are repaired when loading an interrupted conversation; resuming discards events older than five minutes of game time.

The companion application was verified with `bun run check` (types correct, 54 tests passed). The companion application was not started, and no model was contacted.
