# AI Engineer (Rust app)

This folder is the app (the Linux bundle; Windows is the single `AI-Engineer-<version>-windows.exe`, whose console is `<file> cli <args>`): `ai-engineer` (console) and `ai-engineer-desktop` (the window). Keep them together.

- **Window:** run `ai-engineer-desktop`. A first-run wizard asks where your game is and who plays your engineer.
- **Console:** run `ai-engineer` (it plays), or `ai-engineer --help` for the commands: `settings`, `update`, `logs`, `pair`, `stop`...
- **Updates:** current GitHub releases ship the Linux AppImage, not the files needed to update this bundle folder. `ai-engineer update status` reports this copy's update status. Use your package manager for installs it manages.
- **Your settings** are in your user config folder. Keys use your system's credential store by default.

Licence: see `LICENSE`.
