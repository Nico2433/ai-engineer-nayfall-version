# Project docs

| Page | What it is for |
|---|---|
| [How it works](how-it-works.md) | What the engineer does with a request and how it decides, in diagrams, for players. |
| [Every action, step by step](flows/README.md) | The same paths with their files, functions and test cases, for developers. |
| [architecture.md](architecture.md) | The layers the mod is moving to: engine, action, procedure and knowledge, and their rules. |
| [decisions.md](decisions.md) | What is settled and why. Read it before reopening a choice. |
| [coverage.md](coverage.md) | What the engineer can do, which cases check it and what is still unproven. |
| [main-bus.md](main-bus.md) | The owner's bus and red science: how lines are tapped, the ratios, and the rules for the planner. |
| [roadmap.md](roadmap.md) | What is open, and what comes next. |
| [release.md](release.md) | The steps before and during a release, the keys, and how the app updates itself. |
| [performance.md](performance.md) | Keeping the mod cheap per tick, and how the tests measure it. |
| [minimal-relay.md](minimal-relay.md) | What is still in the app and should move to the mod. |
| [protocol-8.md](protocol-8.md) | How the mod and the app talk. |
| [coding-clis.md](coding-clis.md) | Playing through Claude Code, Codex or OpenCode, and how they are kept apart from the computer. |
| [design.md](design.md) | Rules for the desktop window. |
| Production plans | [Finding production](plans/find-production.md), [supply and crafts](plans/supply-and-crafts.md), [production blocks on a bus](plans/bus-blocks.md), [improving what stands](plans/improve.md), [machines powered by a piped fluid](plans/steam-science.md). |
| Combat plans | [Several spidertrons](plans/spidertron-groups.md), [guard turrets sized to the raid](plans/guard-turrets.md). |
| Tools and ownership | [Tools by request](plans/tool-groups.md), [one owner per rule](plans/one-owner.md), [whose request this is](plans/whose-request.md). |
| [research/](research/) | Facts measured in the game: [planet starts](research/planet-starts.md), [space travel](research/space-travel.md), [combat mods](research/combat-mods.md) and [their data](research/combat-mods.json). |

The code is mapped in [../codemap.md](../codemap.md), [../mod/codemap.md](../mod/codemap.md), [../mod/scripts/codemap.md](../mod/scripts/codemap.md) and [../rust/codemap.md](../rust/codemap.md); the rules for changing it are in [../CLAUDE.md](../CLAUDE.md).

A change updates the page it touches in the same commit. A finished plan is removed once what still matters is in the code's comments, a codemap or decisions.md; git keeps the rest.
