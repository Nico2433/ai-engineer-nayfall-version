---
name: headless-web-qa
description: Exercise a running web application in an isolated headless Playwright browser and capture only the application viewport or a specific element. Use for functional QA and visual evidence independent of a locked desktop session.
---

# Headless web QA

1. Read the acceptance criteria and the project's run instructions. Use a local dev server or expressly approved test URL and synthetic accounts or fixtures. Never borrow a personal browser session or test a live production system by default.
2. Use an isolated Playwright browser context with `headless: true`. Set a desktop or mobile viewport appropriate to the flow. Reuse the project's Playwright dependency and browser binaries. If a prerequisite is missing, ask rather than installing it or falling back to an interactive desktop.
3. Navigate to the designated app and verify that any redirects stay within approved origins before collecting evidence. Perform interactions using accessible roles and labels. Check the critical flow, at least one meaningful failure state, and the relevant responsive layout.
4. Capture only the current app viewport (`page.screenshot({ fullPage: false })`) or a specific element (`locator.screenshot()`). Use synthetic data and mask sensitive elements before capture. Do not capture the full scrollable page, the operating-system window, the desktop, the lock screen, another tab, or browser chrome. Do not fall back to a screen recorder or a desktop screenshot tool.
5. Keep artifacts out of Git and avoid uploading them without approval. Share a capture only through a supported attachment or private artifact location; a local path alone may not be viewable from another device. Close the test browser when finished and stop only a server that this QA run started.

Headless Playwright does not depend on a logged-in graphical desktop, but the host, app, and test runner must stay running. A suspended host or stopped service still blocks the check. Browser QA of a Tauri frontend does not verify native dialogs, system integration, or IPC with the installed desktop app.
