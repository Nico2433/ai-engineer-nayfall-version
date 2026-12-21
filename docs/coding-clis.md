# Playing through a coding CLI (Claude Code, Codex, OpenCode)

The engineer can play through a coding CLI you already use, with no API key in this app: choose it in the app's setup or in **Model & keys**. The CLI runs without a window, with its own tools turned off and only the game's tools available. You can set up several and switch with `/ai model`.

- **Claude Code, Codex:** log in with the CLI itself first (`claude`, `codex login`).
- **OpenCode** needs no account. Setup offers a free model (rate-limited), a model on your local server, or signing in to a provider.
  - Its model is an exact `provider/model` (`opencode models` lists them). A name without the provider is looked up; one that fits none or several is refused, saying what to write.
  - For a local server, set the context length on the matching local profile in **Model & keys**. The app passes context and reply limits to OpenCode only when the server and model ID match. OpenCode shortens its own session.
  - **Your saved API keys are lent to it:** the app reads them from your OpenCode, never writes there, and forgets a key you delete. Sign-ins aren't copied, because a copy could log you out: sign in once for the app (`--setup`, Model & keys, or `ai-engineer opencode login`).
- **Versions:** tested with Claude Code 2.x, Codex 0.17x and OpenCode 2.4.x. An older one is refused, a newer one works with a warning in the log.
- **Speed and cost:** every turn starts a program, so it is slower than an API. The app shows no cost, but your subscription's quota is used, so automatic turns are limited per message as with a paid API.
- **Silence:** after a minute without activity the log shows that the app is waiting, with the provider's reason if available. The turn stops after 4 minutes of silence (6 with a local server). A new message waits; Stop interrupts the turn.
- **Cheats** are off unless you turn them on for that profile. With a coding CLI, better leave them off.

## How it is kept apart from your computer

The app serves the game's tools on `127.0.0.1`, with a random port and a password made for each run, only while it runs. Each turn starts the CLI with:

- **A private home** per conversation, in the app's data folder, so it doesn't read your `CLAUDE.md` or `AGENTS.md`, skills, plugins, hooks, settings or other MCP servers. Only the login is linked in. It is kept between turns, so the CLI's own session continues, and deleted when you clear the chat. If such a file lies in the working folder or above it, the turn isn't started.
- **A limited environment:** path, language, terminal, proxy, certificates and the run's password. For a local server that needs a key, OpenCode gets that key through `FACTORIO_LOCAL_KEY`, not a config file.
- **Its own tools off,** by flags for each run; nothing is written to your own CLI configuration. The exact flags are in `rust/crates/engineer-core/src/cli/backends.rs`. If it ever offers or uses a tool that isn't the game's, the app stops it and the turn fails; the details go to the app's log.
- **Its own process group,** ended on Stop and when the app exits or crashes. On Windows, if the app is killed outright, a running CLI finishes its turn first.

A computer with administrator policy files for the CLI (such as `/etc/claude-code/managed-settings.json`), which the app can't keep out, is refused unless you allow it (setup asks).

**Codex** gets a private copy of its model catalog with `tool_mode` set to `direct` for every model. This gives it the game's tools directly instead of the JavaScript `exec` tool that some models would otherwise use.

**OpenCode's free gateway** refuses a request without one of OpenCode's own tools, so it is offered `read` on a path that doesn't exist.

## For developers

`rust/crates/engineer-core/tests/cli*.rs` use stand-in programs. With the real ones, opt-in: `AIE_REAL_CLI=claude-code|codex cargo test -p engineer-core --test cli_real -- --ignored --test-threads=1` checks that a shell command is still refused. Run it when a CLI changes its major version.
