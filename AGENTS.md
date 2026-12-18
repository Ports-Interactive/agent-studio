# Agent Studio 2.0

This branch develops the native Rust desktop in `desktop-gpui/`. Read [the handoff](desktop-gpui/HANDOFF.md) and [build instructions](desktop-gpui/README.md) first. Check `git status -sb` and the worktree path before editing.

- Use `2.0` as the base and integration branch for native work. Use the assigned task branch when working in parallel. Commit only your changes. Keep native commits out of `development`, `beta` and `main`. The 1.x release and push instructions apply only to 1.x work.
- Keep the Svelte mobile PWA and Tauri 1.x app working. Fix shared behavior on `development` first and bring it forward intentionally. Leave release versions and updater settings alone.
- Keep the offline preview runnable. Use fixtures or a separate test profile. Leave installed workspaces, providers, credentials and running apps alone. Keep file, process and network waits off the window thread.
- From the repository root on Windows run `node desktop-gpui/verify.mjs` on the final native candidate. Exercise changed UI in the real window. For changes to the existing app, also follow [the applicable 1.x checks](docs/DEVELOPMENT.md#checks-before-a-push). Report what was simulated and what was tested live.
