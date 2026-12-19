# Agent Studio 2.0 delivery plan

Reference tree `a77256d` contains 1.5.9 (`57c0ac4`) and the two GPUI experiments. This assignment stays on the local task branch. No production data, provider credentials, installed applications, infrastructure, version numbers or updater configuration participate in the migration. The iPhone adoption decision remains with the owner.

## How to track delivery

[Feature parity](FEATURE-PARITY.md) lists individual behavior, reference code, test suites, prerequisites and current evidence. [Status](MIGRATION-STATUS.md) records checkpoints, failed approaches and the next action. [Architecture](ARCHITECTURE.md) records the boundaries between the shared core, host, relay, GPUI and web platform.

A phase is ready when its journeys work in the integrated application, including relevant error cases, with tests on both affected targets. A claim about an interaction needs evidence from an actual window or browser. A test double proves protocol behavior only. A committed component remains in progress until reachable. Work that can proceed independently runs alongside these phases.

## 1. Map the product and establish the reference

- Inspect the handoff, preview, design system, performance rules, capabilities and the other subsystem guides. Trace behavior through `+page.svelte`, component controls, transport, the Rust command registry, tool protocol and relay routes. Cross-check automated tests, including the native smoke scripts.
- Index unassigned tests, commands, message fields and event kinds. Reconcile additions throughout the migration. Keep the existing offline demo and its checks available in a separate launch mode.
- Build 1.x unchanged. Use the repository's synthetic large workspace, fresh browser contexts, loopback relay and hidden Windows desktop. Capture welcome, chat, long history, disclosure, menu, appearance, narrow keyboard and offline flows. Reserve only for actual measurements. Separate browser UI cost, desktop process cost, graphics, heap and WebAssembly memory.
- Exercise the initial GPUI binaries, record the starting points and protect their scrolling, keyboard, text selection and import coverage.

## 2. Make one real turn durable

- Define a framework-free Rust representation of workspace v3, settings, routing, drafts, queued messages, text blocks, operation identity, typed events and failures. Decode the original wire shapes. Preserve additive fields without copying everything per event. Test interleaving, cumulative Unicode updates, stale revisions and reload.
- Adapt the existing Rust host into a separately owned process with no webview, scoped runtime roots and worker-only IO. Keep CLI auth in the selected CLI. Reuse atomic v4 storage and the run and session registries. Start with Codex. Cover detection, sign-in states, model list, new turn, tools, controls, interrupt, queue, follow-up, crash and restart through the actual host.
- Start desktop in a separate profile. Refuse a missing or unsafe root. Keep replay imports read-only. Mount the web shell only after same-origin session verification, retaining an explicit isolated offline demonstration. Use the same reducer and actions for remote replies.

## 3. Rebuild daily chat use

- Make all reachable controls use actual data. Preserve scratch chat identity, account, execution location, per-model choices and next-reply intent. Add history at restart, folders, search, pins, snoozes, ranks, draft and reading state, day divisions, menus and keyboard focus.
- Reproduce the composer across widths with the 1.x tool order, one-line phone state, picker behavior, mentions, commands, templates, images and drag/drop. Preserve pending input on every refusal.
- Show revisioned work in order. Implement selective disclosure, nested agents, questions and forms, live progress, steering, proposals, file changes, retries, rewinds and branch operations. Keep CLI text inert. Parse Markdown, source actions, attachments and previews without trusting prose as commands.
- Fit reusable tokens, themes and fonts to real content. Match screenshots and motion across scales. Test scroll range, paused anchors, collapsed work, streamed updates, selection and window changes.

## 4. Connect every execution route

- Extend the first provider path to Claude Code and Gemini ACP with their actual capability differences. Implement independent accounts, scoped authentication and installation checks, usage, balancing, compaction, context, plugins, MCP, skills, native imports and recovery.
- Implement remote execution through the unchanged relay. Keep ownership, CAS revisions, conflict copies, light conversations, draft exchange, private workspaces and image verification consistent. Test interruptions, reconnection, expiry, tab changes and offline hosts with isolated peers. Keep a browser a controller.
- Include the 1.x unattended server mode. Preserve its isolated service configuration, reauthentication, server heartbeat, CLI checks and process supervision. Distinguish an unattended host from a foreground window in relay leases, read markers, exit and update policy. Validate against disposable files and local peers.
- Implement notifications and foreground communication, WSL discovery and management, native dialogs, diagnostics, tray, startup, resource accounting and controlled background operation. Keep updater compatibility checks offline.

## 5. Cover complex surfaces

- Deliver secure HTML pages and visuals, source/download, tool results, media and file viewers, model interaction, comparisons and screens. Enforce the 1.x sandbox boundaries and host identities.
- Implement static and dynamic workflows including versioned storage, triggers, graph editing, nested runs, waits, leases, command and screen jobs, orchestration and history. Integrate reservation states, chat messages and worktree handling, independently of window visibility.
- Reproduce usage, cost and time reports, settings, customization and shortcuts. Verify active and negative paths from all entry points, including smaller windows.

## 6. Qualify both targets

- Run `node desktop-gpui/verify.mjs` at the repository root and the browser checks in [README](README.md). Run host and relay-client checks separately where needed. Validate wire compatibility against actual 1.x decoders and persistence using synthetic fixtures. Preserve every existing assertion.
- Take repeated, reserved, comparable samples after warm-up. Include cold and warm start, idle and hidden CPU, memory, GPU, frame distribution, queue/stream load, typing, switching, large histories and browser load. Investigate failures and regressions. Report the workload, runtime, environment and limitations for each figure.
- Inspect side-by-side output in native windows and Chromium/WebKit mobile contexts, including short, narrow, high-DPI and reduced-motion views. On the same actual iPhone compare installation, background return, offline shell, keyboard, touch, selection, rotation and memory. Record unavailable hardware explicitly. Keep the existing PWA operational.
- Sweep source, controls, fixtures, missing test cases and UI differences again, correct gaps and rerun affected checks. Provide local commits, run commands, remaining restrictions and a readiness verdict. The owner later authorized a checkpoint push only to the assigned review branch. Keep all production branches, release infrastructure and the existing PWA unchanged.
