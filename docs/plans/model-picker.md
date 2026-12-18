# Plan: secure keys and live model picker

Status: done (secure keys and the live model picker, protocol 5, 0.2.4-0.2.6); extended by per-engineer models (protocol 8, multi-engineer.md step 7). Written for the Bun app: `Bun.secrets`, `app/src/*.ts` and `bun run` below are history. Today the same pieces are `engineer-core` `credentials.rs`/`store.rs` (OS store with a private `credentials.json` fallback), `profiles.rs`/`catalog.rs` (profiles, `ProfileSwitcher`, handoff) and `runner.rs` (the switch at a turn boundary); the owner's `/ai model` and window lists are `bridge.choose_model`.

Roadmap rows "Secure keys" and "Model picker"; decisions 2026-11-30 (free backend choice; API keys in the OS credential store).

Bun 1.4.5: `Bun.secrets.get({service, name})`, `set({service, name, value})`, `delete({service, name})` (the installed `bun-types` declaration is authoritative; the bundled guide's signature differs). On Linux it needs a Secret Service on the user's D-Bus; a locked collection may prompt. `get` returns `null` for a missing key; operation errors throw and must not be read as "no key". Tests use an injectable store, never the real keyring.

`config.json` also holds `rcon.password`: it is treated as a fourth credential (only the helper's copy; Factorio's `config.ini` is untouched).

## 1. Separate credentials from settings
- `app/src/credentials.ts`: injectable store (`get/set/delete`), namespaced by `appId` and backend/endpoint so two installs or servers never share a key; a key is bound to its endpoint (changing a URL never forwards an old key).
- Order: OS store, then env (`AI_ENGINEER_ANTHROPIC_API_KEY`, `AI_ENGINEER_OPENAI_API_KEY`, `AI_ENGINEER_LOCAL_API_KEY`, `AI_ENGINEER_RCON_PASSWORD`), then a private `credentials.json` (0600) with a warning.
- Tests: memory, missing and throwing stores; env precedence; two installs/endpoints; no values in warnings. A formerly keyed endpoint is never silently treated as free.

## 2. Migrate before validation; setup uses the same writer
- `loadConfig` reads legacy JSON before validating (today it rejects Claude without a plaintext key). Every populated slot, inactive providers too, is stored and read back exactly; on an unavailable store, warn and keep the value in the private fallback, retry next start. Sanitized config written last (exclusive 0600 temp + rename). On mismatch, conflict or failed write: keep the original and report.
- `setup.ts`: keep / replace / remove keys without printing them; plaintext fallback only by opt-in. `main.ts` and `scripts/eval-planets.ts` resolve keys async.
- Tests (fake store, temp home): all slots, partial failure, mismatch, rename failure, retry after interruption, locked store, fallback permissions, setup rotation/removal, config stays secret-free on later saves.

## 3. Profile catalog and backend factory
- `app/src/profiles.ts`: stable unique profile names, one `activeProfile`; seeded from the Claude models (when keyed) and every saved local/OpenAI endpoint+model; the legacy selection stays active. Setup can add a model without replacing earlier ones.
- `createBackend(profile, credentials)` extracted from `main.ts`, keeping Claude extensions, local Messages API, OpenAI translation, paid/free semantics, context, effort, cheats. A public projection of name and label only (no URLs). This factory is where CLI backends plug in later.
- Tests: legacy selection, same model name on two backends, missing credentials, keyless local, adapter choice, exact public payload.

## 4. Conversation handoff
- `SavedConversation` gets a history-format tag; `switchBackend` between turns. One shared conversation per session (not per profile or guest).
- Reuse history when the destination accepts its blocks and tool pairs; otherwise seed a bounded deterministic text summary (attributed requests, decisions, completed work, outstanding requests; no reasoning, raw tool payloads or dangling calls), marked as prior conversation, fitted to the destination context.
- Tests: compatible reuse, Claude → local/OpenAI → Claude, legacy files, repeated switch/restart, guest attribution, pending tool use, clear then switch.

## 5. Switch at the runner's turn boundary
- `Runner.requestProfile(name)`: applied in `tick` before `startTurn`, after the current turn and its finalizer end; Stop and chat keep working meanwhile. Validate the new backend before committing; persist and report only after. Keep cursor, pending messages, spend and turn budget; refit world notes; cheats intersection updated on both sides before the next tool call; paid limits, local warm-up, context warning.
- `main.ts`: `model` / `model <name>` on the TTY.
- Tests: switch twice during a held turn plus a queued guest message; idle switch makes no model call; failed activation keeps the old one; clear/stop ordering; reconnect; cheats; paid limits.

## 6. Protocol and owner controls in game
- `PROTOCOL` 4 → 5 (`app/src/game.ts`, `mod/scripts/net/bridge.lua`). The app publishes the public catalog and the confirmed active name after pairing and on change. One pending request per pairing, returned by `poll` until acknowledged by id; never in chat or the model's events. Stale data dropped on re-pair or player removal.
- `/ai model [name]` intercepted in `bridge.player_says` before guest routing; one handler checks `owns_app(player.index)`. `gui.lua`: dropdown only in the owner layout, `on_gui_selection_state_changed` → same handler, by name not row index; pending shown apart from active.
- Switching is not a model tool (catalog parity unchanged). Tests: protocol tests, fake-game tests, `test:game` for parity, owner isolation, unknown names, re-pair cleanup. Dropdown and guest refusal checked by hand in a two-player game.
- Out of scope: per-engineer profiles (multi-engineer). CLI backends were added afterwards (`app/src/cli/`, roadmap row "CLI backends").
