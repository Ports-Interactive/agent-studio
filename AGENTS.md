# Agent Studio 2.0

## GPUI migration for Claude and Codex

Start in the `2.0` checkout or its assigned task worktree. Check `git status -sb` and `git worktree list` before editing. Read [the migration handoff](desktop-gpui/HANDOFF.md) for the current scope and [the build guide](desktop-gpui/README.md) for setup and checks.

- Develop both targets together in `desktop-gpui/` — the native Rust desktop and the GPUI WebAssembly PWA. Share Rust state, behavior and reusable components. Tailor layout, navigation and input to each platform. Keep Windows APIs behind target checks.
- Keep the Svelte PWA in production throughout the migration. At the end, compare both PWAs on a real iPhone using [the device checklist](desktop-gpui/README.md#browser-and-pwa-preview). The user will decide whether GPUI replaces Svelte. Keep the Svelte implementation and its transport working until then.
- Use [the starter assignments](desktop-gpui/HANDOFF.md#independent-starter-assignments) to scope the requested work. Give concurrent writers separate worktrees based on `2.0` and agree on ownership of shared files. Commit only your changes. Integrate one task at a time against the latest `origin/2.0` and verify the combined result before pushing to `2.0`.
- Keep migration commits out of `development`, `beta` and `main`. The 1.x release and push rules apply only to 1.x work. Maintain Tauri and Svelte on `development`, fix shared behavior there first and bring those fixes forward deliberately. Leave release versions and updater settings alone.
- Keep the offline preview runnable. Use fixtures or a separate test profile. Leave installed workspaces, providers, credentials and running apps alone. Keep file, process and network waits off the window thread.
- Run `node desktop-gpui/verify.mjs` from the repository root on Windows for the final native candidate. Exercise changed UI in the real window. For browser changes, build the PWA and run [the browser checks](desktop-gpui/README.md#browser-checks). Run both sets for shared code. Changes reaching 1.x also need [the applicable 1.x checks](docs/DEVELOPMENT.md#checks-before-a-push). Report what ran on a device, in emulation or with simulated data.

Keep this migration section aligned in `AGENTS.md` and `CLAUDE.md`.
