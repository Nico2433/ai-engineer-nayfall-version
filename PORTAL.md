**Beta, and a fork.** This is "AI Engineer (Nayfall version)" (mod name `ai-engineer-nayfall`; it replaces the original `ai-engineer` and can't run with it), the AI Engineer fork at [github.com/Nico2433/ai-engineer-nayfall-version](https://github.com/Nico2433/ai-engineer-nayfall-version), based on [jhacc/ai-engineer](https://github.com/jhacc/ai-engineer) by Xvv (MIT). Expect bugs, and report them on GitHub.

A second engineer that plays alongside you. Tell it what you want ("automate green science", "defend the base", "clear the nest I pinged") and it walks, mines, crafts, builds and fights like a player, using only what it carries or what you let it take. Autopilot builds the early game by itself. It handles modded planets (Lignumis, Obsidiax, Fulgora, Gleba), modded enemies and turrets, and keeps a memory of its chests, places and vehicles.

Mods can't reach the internet, so a helper app on your computer connects the game to the model you choose: a local model (Ollama, llama.cpp, any Chat Completions server), Claude, an OpenAI-compatible API, or Claude Code, Codex or OpenCode.

## Install

1. Download the app from [the fork's releases](https://github.com/Nico2433/ai-engineer-nayfall-version/releases) (Linux AppImage or tar.gz, Windows zip). It isn't signed.
2. Install the mod from the app (Settings → Factorio mod, or `ai-engineer mod install`); it carries the matching version.
3. Choose your model in the app's setup, and let it turn on RCON (close Factorio first).
4. Host a multiplayer game (a private one is fine) and type `/ai-pair <code>` with the code the app shows.

## Commands

- `/ai <message>`: a quick message to your engineer. The AI Engineer shortcut button (or Ctrl+Shift+E) opens the chat window.
- `/ai stop`, `/ai clear`, `/ai autopilot`, `/ai help`
- `/ai-cam`: follow your engineer with the camera

Full guide: [github.com/Nico2433/ai-engineer-nayfall-version](https://github.com/Nico2433/ai-engineer-nayfall-version)
