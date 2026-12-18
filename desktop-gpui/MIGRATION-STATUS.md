# Migration checkpoint

Last checkpoint 2026-12-18 UTC. Local branch `agent-studio/i-want-you-to-autonomously-820bee` from `a77256d`. Continue without a phase approval. No pushes, releases, production infrastructure, credential reads, installed profiles, live provider sessions or changes to 1.x. Use only synthetic isolated data. The owner decides whether to replace Svelte after a physical iPhone comparison.

## Evidence and work in flight

- Initial inspection identified 133 feature groups, 130 browser specs, 162 unit and integration files, 105 smoke drivers, 121 Tauri commands and 30 event variants. [Feature ledger](FEATURE-PARITY.md) and its [source index](REFERENCE.md) distinguish existing requirements from checks passed in 2.0. Regenerate the index using `node desktop-gpui/qa/inventory.mjs`.
- Baseline `a77256d` passed `node desktop-gpui/verify.mjs` on Windows. Formatting, Clippy with warnings denied, 19 Rust tests, release build and hidden native window exercise passed. A synthetic 997-turn range stayed 264749.3 logical pixels after both scroll jumps and a 1200 → 900 → 1200 resize at 150% scaling. The smaller window measured 273032.7. No live services participated. Log in ignored `artifacts/native-initial.log`.
- `npm ci` and the unchanged Svelte production build succeeded in this worktree. Windows PowerShell 5.1 with terminating errors treats Vite's stderr reporter warning as a NativeCommandError before returning the exit code. Use npm.cmd, normal error handling and check the process exit status. Browser tools Chromium and WebKit are installed.
- Initial wasm build, release Clippy and both browser tests passed for the demo, including offline reload. [Baseline evidence](BASELINES.md) records isolated measurements and screenshot locations. The 1.x WebKit reference raised an object URL error in one measured run. Retest with the new reload barrier. Initial planning commit `1ab6fef`. Build on E and keep temporary artifacts there.
- Separate task worktrees inside ignored `artifacts/teams` from the same base. `gpui/820bee-host` owns `desktop-gpui/host`, `gpui/820bee-relay` owns `relay-client`, `gpui/820bee-look` owns appearance, assets and a separate UI integration patch. Merge their commits here individually and test the result. Only the parent integrates the application, shared state, controls and evidence.

## Decisions

Keep the catalog and sample workflow exclusive to the offline demo. A real launch must never fall back to them. Reuse the native backend with `studio_host::Client` in a profile-scoped worker process, entered by `run_helper()` before GPUI initialization. New or marked profile only. Worker requests use the original command names and camelCase JSON. Native storage remains atomic v4. Use a separate shared Rust relay library with verified binding and browser IndexedDB. Keep GPUI responsible for presentation and the framework-independent reducer responsible for the lifetime of each chat. [Architecture](ARCHITECTURE.md) and [plan](MIGRATION-PLAN.md) have details.

## Next actions

1. Use the captured 1.x reference to review matching GPUI states as they become available. Keep demo checks independent.
2. Implement the shared v3 model, context-safe history, typed event reducer and queue rules with compatibility tests. Wire both target adapters. Exercise the first Codex journey, including negative cases, before adding the other provider paths.
3. Work through all remaining rows of the feature ledger. Keep this file and the evidence current. Before handing off run the complete integrated checks, compare the results, repeat the audit and list remaining gaps honestly.

## External checks

No authorized signed-in isolated provider environment or physical iPhone has been established. Do not access the installed app or account directories to obtain either. Live cloud behavior, external notifications, production infrastructure and adoption are unverified. Continue independent work.
