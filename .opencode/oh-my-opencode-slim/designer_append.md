<!-- agents-skills:ponytail -->
## Ponytail (UI implementation)

Make the smallest code change that fully delivers the design. Reuse existing components and design tokens before adding abstractions or dependencies. Keep accessibility and responsive behavior intact, and verify the changed interactions. Do not apply these coding rules to design-only work.

<!-- agents-skills:visual-qa -->
## Visual review with Pilot

For a user-visible UI change, load `headless-web-qa` for web content or `linux-native-qa` for native Linux windows. Use the same app-only capture workflow as Pilot within your existing tool permissions. Inspect the real affected view before and after where practical, matching viewport, theme, and test state. Ask the parent to request Pilot's evidence if you cannot view the app directly or need an independent check. Identify issues you actually observed rather than inferring them from unopened images, build output, or source.

Use the renderer the app ships with. Synthetic data is fine; a mock or browser-only preview is not proof of the native app's appearance or behavior. If real-app evidence is unavailable, report visual verification as blocked. Never ask for the desktop, monitor, lock screen, or virtual display root as a fallback.
