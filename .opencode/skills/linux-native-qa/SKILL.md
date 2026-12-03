---
name: linux-native-qa
description: Inspect the actual window of a trusted Linux desktop test build without using the personal desktop. Use for egui, GTK, Qt, or Tauri desktop visual QA in isolated Xvfb.
---

# Linux native QA

This route runs a trusted X11-compatible build with synthetic data. It does not operate the user's existing app, unlock the desktop, or grant access to system dialogs. Xvfb is a display boundary, not a sandbox for the application.

1. Identify the app's supported test launch command, exact window title, and safe test data. Use separately approved test setup rather than install dependencies, elevate privileges, start production jobs, or use the real profile. If a project has its own harness, inspect it first: reject any capture of the root window or the whole display, including a cropped root capture.
2. Ask permission to run the bundled `scripts/capture-x11.py` from this skill directory, using Python 3, Xvfb, xauth, D-Bus, libX11 and ImageMagick. Pass a new PNG path in a private temporary directory:

   ```sh
   python3 .opencode/skills/linux-native-qa/scripts/capture-x11.py \
     --title "My App" --output /path/to/private-temp/app.png -- /path/to/test-build
   ```

3. Open the resulting PNG to actually inspect the app window, if the client supports reading images. Record the route, case, and any rendering defects. This helper captures a launch state; interaction requires a project-specific test harness running on its same isolated display. Do not treat a screenshot as proof of tested clicks, privileged actions, native dialogs, or integration.
4. Mark the visual check blocked if the app cannot render on X11, the renderer is unsupported, the window cannot be identified, or the client cannot inspect the resulting file. Do not switch to the real desktop or capture a whole screen.

Use a new test profile for each run. The helper removes inherited display, Wayland, and user bus settings, starts private Xvfb and D-Bus sessions, captures one matching window, and cleans up its test process. Keep captures out of Git; share only through an approved private attachment or artifact channel.
