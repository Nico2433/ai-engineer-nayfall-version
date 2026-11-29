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
| `/ai help` and the ? button | done | |
| Modded test harness (`test:modded`, Lignumis) | done | |
| Danger map and corpse recovery | done | `danger.lua`, `corpse.lua` |
| World profile (`/ai world`) for modded starts | done | `world.lua`; checked on Lignumis |
| Task queue (`tasks.lua`, `queue` tool) | done | |
| Tasks view in the chat window (owner controls) | done | Not yet seen in a real game |
| Goals and prompt from the world profile | planned | |
| Factory planner: `calc` tool and a Planner tab | planned | Trees first; byproducts and oil later, with fluids in goals |
| Extermination mode: targets by pollution/base, war loadout (grid energy budget), turret creep, spidertron | planned | Needs the task queue |
| Recipe index cache, after measuring a big modpack | planned | [performance.md](performance.md) |
| Faster tests: SPEED 30 for the other test scripts once each passes at it | planned | autopilot: x24 real |
| Generic bootstrap for non-vanilla starts | planned | On Lignumis a stone-brick goal sits idle: its first step is trigger research (craft 10 lumber) the goal executor doesn't do outside vanilla, and bricks need 12 technologies there |
| Shorter goal tool results (the full task list and plan repeat each other) | planned | They fill a small local context |
| Minimal relay migration, steps 3-6 | planned | [minimal-relay.md](minimal-relay.md) |

## New tools

None chosen yet. Add each with: what the player asks for, why existing tools can't do it, whether it is a job, and its cost in model turns.

Known gaps from the upstream docs worth considering:

- Oil and fluid production chains: the goal executor does not handle them.

## Improvements and optimizations

None chosen yet. Measure first ([performance.md](performance.md)); record the before and after.

## Dev environment

- Integration tests (`bun run test:game` and the `test:*` scripts) need a Factorio binary. `scripts/factorio.ts` looks in the usual Steam paths, including Steam as a Flatpak (`~/.var/app/com.valvesoftware.Steam/...`); elsewhere set `FACTORIO_BINARY`.
