# Desktop app: three design directions (2026-12-03)

Status: done and built (checked at 0.2.75): the owner picked A as the base with C's wizard and next-step wording and B's tray menu, implemented in `rust/crates/ai-engineer-desktop` (sidebar pages Status, Model & keys, Settings, Logs; 4-step wizard; tray with Show, Start/Stop, Quit; a collapsible "Recent activity" with the last 5 actions; 720x480 minimum, 900x600 default; Ctrl+Q quits, F5 refreshes the model list). Not built, by decision: the light variant and the Theme choice (`theme.rs`: dark only). The page below is the design as written, mockups are SVG/PNG drawings, not screenshots; since then the window also shows each engineer's row and model (multi-engineer.md).

Design only, no production code at the time. Context: [docs/plans/rust-app.md](../../plans/rust-app.md) (egui/eframe, Windows + Linux, tray, start with the OS, auto-update). Every setting comes from the console setup (`engineer-core/src/setup.rs`, formerly `app/src/setup.ts`) and the README.

Mockups are SVG at 900x600 (1x) with a PNG export of each (made with `rsvg-convert`). They are drawings of egui-style widgets, not screenshots. The window minimum is **720x480**: all layouts below hold at that size (the sidebar and cards shrink, nothing needs a second column).

## What every direction must cover

| Need | Where it lives |
|---|---|
| Status (running, game connected, paired player, provider+model, doing now, last error) | Status card / panel / home card |
| Start / Stop | One big button in the status card, same words in the tray menu |
| Pairing code | Home, with Copy. Shown large while unpaired, small once paired |
| Provider + model | Two dropdowns (provider first, then its models). Providers show found / not running / needs key |
| Keys | Per provider, "Set / Replace / Remove". Stored in the OS keyring, never shown |
| Game connection | Detected Factorio config (incl. Steam Flatpak) first, manual host/port/password second |
| Behaviour | Engineer name, humor, effort, think, cheats (per model, off) |
| App | Start with the OS, close to tray, updates (Automatic / Tell me / Off), Check now, version |
| Logs | Recent lines, Copy, Open folder |
| Tray | Show, Start/Stop, Quit |

## Visual language (all three, implementable in egui)

Dark theme, warm Factorio-like orange as the only accent. Every colour is one `egui::Visuals` field; no blur, gradients or web effects.

| Role | Dark | Light variant |
|---|---|---|
| Window bg / panel / raised | `#171615` / `#211f1d` / `#2b2825` | `#f6f2ea` / `#ffffff` / `#ece5d8` |
| Border | `#403b36` | `#cfc6b6` |
| Text / muted | `#ece6dc` / `#a39b90` | `#26221d` / `#6a6358` |
| Accent (primary button, selection, toggle on) | `#f0a030`, text on it `#1a1206` | `#d98a12`, text `#ffffff` |
| OK / warning / error | `#78c47c` / `#ebc34f` / `#ee6a5e` | `#2e8b3a` / `#9a6b00` / `#c0392b` |
| Focus ring | `#ffd98a`, 2 px | `#1a1206`, 2 px |

- Light variant: same layouts, swap the table. Follows the OS theme by default (`egui` `ThemePreference::System`) with a Theme choice (System / Dark / Light) under App settings.
- Fonts: bundle one humanist sans (Noto Sans or Inter, ~400 KB) so Windows and Linux match, and a mono for the pairing code. egui's default is fine for a first build.
- Contrast: body text on panels is above 12:1, muted text above 6:1, orange text on dark above 8:1; status never relies on colour alone (a word always sits beside the dot).
- Sizes: body 13 px, headings 20 px, buttons 30 px high (40 px for the main Start/Stop), 8 px grid.

## UX rules applied everywhere

- **Progressive disclosure**: first look shows only what a player needs (state, one button, a code, a model). Server address, context length, effort, cheats and RCON fields sit one click deeper (collapsing headers or Advanced).
- **Clear primary action**: one orange button per screen. Start is orange when stopped; Stop is an outlined red button when running, so it can't be hit by accident while still being easy to find.
- **Status visibility**: the state (word + dot + model) is visible on every screen, in the sidebar / panel header / tray tooltip. The last error stays until dismissed, with a plain sentence and "Open log".
- **Error prevention**: Claude API is greyed with "needs an API key" until a key is set; keys are checked on entry ("Anthropic accepted this key"); the server address has a Test button; cheats are off by default with a one-line warning; "Enable RCON for me" asks the player to close Factorio first and says a backup is made; Reset and Remove ask to confirm.
- **Recovery**: every error says what to do (start Ollama, host a multiplayer game, add a key). Model changes apply after the current turn and say so. Update installs keep the previous version.
- **Consistency**: same names as the game and README (Stop, Model, Pairing), the same two dropdowns everywhere, toggles for on/off, segmented buttons for 3-4 fixed choices, dropdowns for lists.
- **Keyboard and focus**: Tab order follows reading order (status, primary button, pairing, model, then page content); visible 2 px focus ring; Space/Enter activate; Ctrl+S is never needed because nothing needs saving (changes apply immediately, errors are shown inline). Esc closes open dropdowns and wizard steps; `Ctrl+Q` quits; `F5` refreshes the model list.
- **Small windows**: min 720x480; text wraps, panels scroll vertically only.
- **Secrets**: keys are shown only as "set / not set" and the first characters of the type (`sk-ant-••••`), never copyable.

---

## A. Dashboard with a sidebar

Files: [a-home](a-home.png) · [a-model](a-model.png) · [a-settings](a-settings.png) (each also `.svg`)

**Rationale.** The familiar app shape: a left sidebar with four pages and a status pill that is always visible. Status is the front page, and the model dropdowns are repeated there for quick switching during play.

**Information architecture**
- Status: status card (Start/Stop), last error, pairing, quick provider/model.
- Model & keys: provider, model, detected providers, then the provider's own fields (server address, key, context, think, cheats, effort).
- Settings: collapsing headers Game connection, Engineer, App & updates.
- Logs: recent lines, Copy, Open folder, Level filter.
- Sidebar footer: state pill, model, version. Tray: Show, Start/Stop, Quit.

**Trade-offs.** + Everything one click away, easy to grow, best for the "host with friends" player who watches status. + Maps directly to `egui::SidePanel` + `CentralPanel`. - Biggest window; the sidebar costs 176 px at 720 wide (collapse it to icons below 800 px). - More "app" than needed for a user who sets it up once.

## B. Tray-first compact panel + separate settings window

Files: [b-panel](b-panel.png) · [b-model](b-model.png) · [b-settings](b-settings.png)

**Rationale.** After setup the app should disappear. The main window is a small panel (400x520) opened from the tray: state, Stop, pairing, model dropdowns, nothing else. Everything else lives in a separate Settings window with tabs.

**Information architecture**
- Panel: status card, Start/Stop, last error, pairing code, provider + model, footer (Settings…, Logs).
- Settings window, tabs: Model & keys · Game · Engineer · App · Logs (tab order = setup order).
- Tray menu: Show AI Engineer, Start/Stop, Quit; left click opens the panel.

**Trade-offs.** + Least intrusive while playing, matches how people treat helper tools, small to build for the panel. - Two windows to manage (focus, closing, single instance). - A tray is not guaranteed on GNOME without an extension; the plan already says close only hides when a tray host exists, so the panel must also work as a normal window. - Settings are hidden behind a gear, so first-run needs a prompt ("Set up" button on the panel when no model is configured). - The 400x520 panel is below the 720x480 rule; it is a compact mode, the Settings window follows the rule.

## C. Guided: status card home + setup wizard

Files: [c-home](c-home.png) · [c-wizard](c-wizard.png) · [c-settings](c-settings.png)

**Rationale.** Most users are players, not developers. The first run is a 4-step wizard (Game → Engineer's brain → Name → Start) that detects what exists (Ollama, Flatpak Steam config, CLIs) and fills defaults. After that the home is one centred card that tells the next thing to do ("Waiting for you to pair", code in large type). Settings are a single page of collapsing headers.

**Information architecture**
- First run: stepper with Back/Next, each step one question; Advanced stays collapsed.
- Home: one status card with the state sentence, the pairing code while unpaired, facts (game, model, last error), Stop, Change model….
- Settings (one scrolling page, left jump list): Model & keys, Game, Engineer, App & updates, Logs.
- The wizard can be re-run from Settings ("Run setup again").

**Trade-offs.** + Lowest chance of a wrong setup, best for first-time players, fewest decisions on screen. + Home always says what to do next. - Slower for experienced users (mitigated by the Settings page and Change model…). - Two flows to build and test (wizard and settings must share the same validation). - The home has fewer details (no activity log, no quick dropdowns) unless the user opens Settings.

---

## Comparison

| | A Sidebar | B Tray-first | C Guided |
|---|---|---|---|
| First-run for a beginner | OK (pages in order) | Weak (needs a prompt) | **Best** |
| Daily use while playing | **Best** (full status, quick switch) | **Best** (stays out of the way) | Good |
| Power user and multiplayer host | **Best** | Good | OK |
| Build cost in egui | Low | Medium (two windows, tray focus) | Medium (wizard + settings) |
| Works without a tray (GNOME) | **Yes** | Needs fallback | Yes |
| Fits 720x480 | Yes (collapsible sidebar) | Settings only | Yes |

## Recommendation

Build **A as the base, with C's first-run wizard and C's "next step" status wording** on the home:

1. One window, four pages, sidebar and status pill from A (works on every desktop, supports hosts and power users).
2. When no model is configured, open C's wizard instead of the empty Model page; it reuses the Model & keys widgets, so there is little extra code.
3. Add B's tray menu (Show, Start/Stop, Quit) and "close to tray" as already planned; a compact B-style panel can be added later without changing the core.

Open points for the owner: whether the engineer's chat history/activity feed belongs on the home (not mocked; suggest a 5-line "recent" list under the status card), and whether the Theme choice (System/Dark/Light) ships in the first version.

## Regenerating

The SVGs were produced by a small Python script (not kept in the repo). Edit the SVG by hand or ask for the script to be added under `docs/design/rust-app/` if you want to tweak it. PNG: `rsvg-convert x.svg -o x.png`.
