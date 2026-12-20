# The desktop window's design

One window with a sidebar (Status, Model & keys, Settings, Logs), a 4-step wizard while no model is set up, and a tray menu (Show, Start/Stop, Quit). Dark theme only. Colours are in `rust/crates/ai-engineer-desktop/src/theme.rs`: a warm orange is the only accent.

Rules for any change:

- **The first look shows only what a player needs:** the state, one button, the pairing code, the model. Addresses, context, effort and cheats are one click deeper.
- **One main button per screen.** Start is orange; Stop is outlined red, easy to find and hard to press by accident.
- **The state is always visible,** as a word beside its dot: never colour alone.
- **Every error says what to do.** The last one stays until dismissed.
- **The same names as in the game:** Stop, Model, Pairing.
- **Keys show only as set or not set.**
- Use explicit Save buttons for keys, servers and the game connection. Say when a model change takes effect: after the current turn.
- At least 720x480 (900x600 by default): text wraps, panels scroll only vertically. Body 13 px, headings 20 px, an 8 px grid, a visible focus ring, Tab in reading order.
- Contrast above 12:1 for text on panels, 6:1 for muted text.
