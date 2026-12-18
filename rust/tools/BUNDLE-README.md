# AI Engineer (Rust app)

This folder is the app (the Linux bundle; Windows is the single `AI-Engineer-<version>-windows.exe`, whose console is `<file> cli <args>`): `ai-engineer` (console) and `ai-engineer-desktop` (the window). Keep them together.

- **Window:** run `ai-engineer-desktop`. A first-run wizard asks where your game is and who plays your engineer.
- **Console:** run `ai-engineer` (it plays), or `ai-engineer --help` for the commands: `settings`, `update`, `logs`, `pair`, `stop`...
- **Updates:** the app checks this project's GitHub releases. Installing one is checked against a signed manifest and
  SHA-256 sums, happens after you quit the app, and keeps the previous version: `ai-engineer update rollback` goes back.
  `ai-engineer update status` says whether this copy updates itself. Installs made by a package manager are updated there.
- **Your settings** are in your user config folder and are not touched by an update. Keys live in your system's credential store.

Licence: see `LICENSE`.
