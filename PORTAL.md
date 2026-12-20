**A second engineer that plays with you. Tell it what you want in chat, and it goes and does it like a player would.**

*Beta, and a fork of [AI Engineer](https://github.com/jhacc/ai-engineer) by Xvv; it can't run together with the original. Found a bug? [Tell me on GitHub](https://github.com/Nico2433/ai-engineer-nayfall-version/issues).*

## What you can ask

- "Automate green science at 1 per second"
- "Build this blueprint here"
- "Defend this spot" with a ping on the map
- "Clear these nests, your gear is in these chests"
- "Bring your tank", "go to Vulcanus"
- "This chest is yours for storage", "if your tank breaks, build a new one"

It walks, mines, crafts, builds and fights with what it carries or what you let it take. If it can't do something, it says what is missing.

## What else it does

- **Autopilot:** keeps building and researching between your requests.
- **Your mods:** it reads the items, recipes, planets, enemies and weapons of the game you have loaded.
- **Friends:** you decide who can talk to it. Several engineers per player.
- **Remembers** its chests, places, vehicles and your orders, saved with the game.

## It needs an app

Mods can't use the internet, so a small app on your computer connects the game to an AI model:

- **Free, on your own computer:** Ollama, llama.cpp and others. Needs a graphics card.
- **Claude** or any **OpenAI-compatible API**, with your key.
- **Claude Code, Codex or OpenCode.** OpenCode has free models.

## Install

1. Download the app for Windows or Linux from [GitHub](https://github.com/Nico2433/ai-engineer-nayfall-version/releases). It installs the matching mod and helps you choose a model.
2. Host a multiplayer game (a private one is fine).
3. Type `/ai-pair <code>` with the code the app shows.

Then `/ai <message>`, or Ctrl+Shift+E for its window.

Only the host needs the app; friends need the same version of the mod. A player who wants an engineer of their own, played by their own model, runs the app too and connects it to the host's RCON.

[Full guide and source code on GitHub](https://github.com/Nico2433/ai-engineer-nayfall-version)
