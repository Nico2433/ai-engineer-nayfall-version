# Roadmap

Status values: `planned`, `in progress`, `done`, `dropped`.

## Architecture

| Item | Status | Link |
|---|---|---|
| Minimal relay step 1: protocol version | done | [minimal-relay.md](minimal-relay.md) |
| Minimal relay step 2: tool catalog in the mod | done | [minimal-relay.md](minimal-relay.md) |
| Config: `config.json` as the source, map settings for access/cheats/pollution, llama.cpp in setup | done | [decisions.md](decisions.md) |
| OpenAI-compatible provider (Chat Completions) | done | `app/src/openai.ts` |
| Engineer name (`/ai name`) | done | |
| Background app: systemd user service, admin pairing without a code | done | README |
| Minimal relay migration, steps 3-6 | planned | [minimal-relay.md](minimal-relay.md) |

## New tools

None chosen yet. Add each with: what the player asks for, why existing tools can't do it, whether it is a job, and its cost in model turns.

Known gaps from the upstream docs worth considering:

- Oil and fluid production chains: the goal executor does not handle them.

## Improvements and optimizations

None chosen yet. Measure first ([performance.md](performance.md)); record the before and after.

## Dev environment

- Integration tests (`bun run test:game` and the `test:*` scripts) need a Factorio binary. `scripts/factorio.ts` looks in the usual Steam paths, including Steam as a Flatpak (`~/.var/app/com.valvesoftware.Steam/...`); elsewhere set `FACTORIO_BINARY`.
