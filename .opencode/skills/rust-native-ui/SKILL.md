---
name: rust-native-ui
description: Choose, build, or migrate a Rust desktop UI using egui and eframe without a WebView. Use for native desktop tools, existing egui apps, or evaluating a Tauri/Svelte replacement. Do not use for backend-only Rust or browser-first apps.
---

# Rust desktop UI with egui

## Choose the host

- Use egui with eframe for desktop tools, editors, and dashboards when a Rust UI without a WebView is a requirement. egui draws its own widgets; desktop integration and accessibility still need testing.
- Keep the current frontend when browser access or mature web components matter more than removing the WebView. A full terminal emulator, rich text editor, or browser media stack needs a replacement plan before migrating.
- For an existing egui app, read `Cargo.toml`, `Cargo.lock`, and the UI entry point. Use the APIs for the locked version and keep its renderer and feature flags unless the task calls for changing them. Keep crates that exchange egui types on compatible versions.

## Keep rendering and work separate

- Keep domain logic, persistence, and long-running jobs outside the UI. Have workers send status, errors, and progress through a channel or existing event mechanism. Closing or minimizing the window must not stop jobs intended to run independently.
- Never block the UI on disk, network, subprocesses, decoding, or database work. Bound event queues and coalesce frequent progress updates. In eframe, wake the UI with `Context::request_repaint` when new state arrives; use timed redraw only for screens that need it.
- Reuse textures and GPU resources. Load visible thumbnails or models first, bound caches, and virtualize large lists. Use `wgpu` integration when a custom viewport needs it; do not introduce a 3D renderer for a forms-only app.
- Give repeated widgets stable IDs based on domain identifiers, not row positions. Check keyboard navigation, accessible labels, scaling, and window resizing.

## Migrate one workflow before committing

- Reuse the existing core. For a Tauri app, identify what lives in IPC handlers and keep path validation, confirmation, privilege separation, and error behavior when moving that boundary. Do not expose a general-purpose shell through the UI.
- Test the hardest desktop interaction first: outbound drag-and-drop into another app, native file pickers, clipboard, GPU preview, or terminal behavior. Verify it on the actual targets (including Wayland and X11 when supported); dragging within an egui window does not establish cross-app drag support.
- Compare a standalone release build with the existing app using the same data and machine. Measure startup, idle CPU and total memory (including child processes), then repeat during a representative workload. Report what was not measured; do not infer savings from bundle size.

References: [egui](https://docs.rs/egui/), [eframe](https://docs.rs/eframe/), [Tauri process model](https://v2.tauri.app/concept/process-model/). Select the project's dependency version in the Rust docs.
