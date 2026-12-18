# Activity, work history and agent panels

The shared GPUI module under `src/history/` receives domain messages and emits requests to its owner. It never opens a file named by a tool or launches a process. Host and Viewer authorize and load recorded outputs using a run ID, activity ID and optional image index.

## Scope and integration

The reference consists of `MessageView.svelte`, `ToolActivity.svelte`, `ToolResult.svelte`, `ToolResultImage.svelte`, `ReplyFooter.svelte`, `SubagentPanel.svelte`, `RunningSubagents.svelte`, `FileChanges.svelte`, `DiffTable.svelte`, `PlanPanel.svelte`, `NativeWorkflowPanel.svelte`, `BackgroundWork.svelte`, their CSS, browser specs and associated TypeScript data functions. The controller keeps responsibility for the chat feed, message headings, media and artifact cards, provider actions, cost and time reports, panel placement, resize controls and session lifecycle.

The API uses one `Entity<history::History>` per workspace. Observe the entity for mounted clocks and subscribe to `history::Event`. Calls that return GPUI elements run under `entity.update(cx, |state, cx| ...)`. `history::Style { compact, size, motion }` uses the scaled chat size.

- `History::new(cx)` constructs state. `reply(&Chat, index, style, window, cx)` returns the answer, ordered reply parts, footer toggles and the single open panel. Each part has the original steer, heading flag and timestamp, plus any interim message at its end. Build each `Row::View` as given, send `Row::Progress` through the parent's message parts with the original block index, and draw the current hold control at `Row::Reservation`. Pass the active hold and question-tool IDs via `reservation` and `writing` before rendering a running reply. `toggle_usage(chat_id, message_id, cx)` cooperates with its time control.
- `is_open(chat_id)`, `panel(&Chat, style, window, cx)` and `close_panel(chat_id, cx)` let the parent place the agent panel beside its conversation or inside the phone drawer. A competing artifact closes it. `forget(chat_id, cx)` and `clear(cx)` invalidate local state on deletion or session end.
- `background(&Value, cx)` accepts the native background work event. `is_monitored(chat_id)` describes current host state. The controller owns post-completion quiet periods, presence and notification delivery.
- `Event::Read` carries the originating chat, message, connection, method and arguments with a dedicated reply channel. The controller revalidates ownership against current session and chat data. `Event::Image` opens an already loaded image in the shared viewer. `Event::Changed` invalidates dependent layout. `Event::Opened` notifies the side-panel owner.

## Components

| Responsibility | Files | Evidence |
| --- | --- | --- |
| Split by steering ordinals, interim answers, reasoning, published compactions and progress. Handle older CLI notices and usage-limit endings. | `timeline.rs`, `activity.rs` | Chronology oracle, including duplicate thoughts and fallback closing comments. Stable closed replies with no steers or interim messages retain just answer indices and a disclosure bit. |
| Top-level and nested calls, provider statuses, grouped verbs, per-call labels, elapsed time, progress, facts and hook details. | `grammar.rs`, `groups.rs`, `live.rs`, `icons.rs` | Synthetic call matrix and folding sequence compared with TypeScript. The six-call live summary has a disclosure for the rest. A reactivated or expanded item remains inspectable. |
| Motion during active work. Brief entrance, count and outcome transitions, measured folding and highlights on active verbs. | `motion.rs` | Measured heights drive offsets. The disappearing copy contains no controls. The highlight only changes glyph opacity and pauses between sweeps. Reduced motion disables both. |
| Recorded output, inline commands and JSON, previews, command hooks, Copy, retries, lazy images, explicit legacy shortening notices. | `results.rs`, `transcript.rs`, `ui.rs` | Validates owner, connection, run, tool revision, generation, response ID, image type and header before displaying a result. Cache pressure applies only to idle entries. |
| Aggregate file edits across overlapping hunks, additions, renames, unavailable records and reversions. Split memories from source changes and preserve raw per-call hunks. | `changes.rs`, `changes/combine.rs`, `files.rs` | Net changes for 103 sample conversations compared with 1.x, including 80 sequences of 12 overlapping edits. Whole-chat and response task tickets resolve independently. `file_totals` includes additions and memories like 1.x Compare. |
| Subagent identity, delegation, panel navigation, task, chronology, outcomes, background ownership and reading position. | `agents.rs`, `panel.rs`, `background.rs` | TypeScript comparisons, nested ownership and cycle tests, updates while following, scrolling away, resize clamping, expansion and catching up to an end reached before the next update. |
| Footer modes and controls. | `footer.rs`, `state.rs` | One panel per response including the time panel. Provider plans, legacy sequences, native Claude runs, agent previews, background work and clocks. Store disclosure state per chat, message, agent and part. |

## Verification

Run from the worktree root with Node's TypeScript support, then use the target-specific build checks in [README.md](README.md).

```powershell
node desktop-gpui/src/history/icons.mjs
cargo test --manifest-path desktop-gpui/Cargo.toml --locked --release -p studio-gpui --bin studio-gpui history::
```

The module lab built Windows release and the WebAssembly PWA, passed both release Clippies with warnings denied and ran 17 history tests plus four workflow-history tests. `reference.mjs` runs pure 1.x functions over Rust-provided JSON. Fixtures cover a 5,000-call folded transcript, 512 three-block combinations, 50,000 lines of copied data, a mismatched host reply and corrupt media as well as comparison columns, late tickets, wrong owners, changed connections and expired reader leases. These data sizes are regression examples.

The isolated lab used `artifacts/teams/look/artifacts/appearance` under the assignment. `histref03` captured the 1.x Svelte fixture locally. `histnat02` exercised real Windows GPUI at 1.5× on a private desktop with a synthetic host. The same saved text and activity were used for layout comparison. The comparison prompted changes to muted reasoning, chevrons, border rules, command prompts, exit chips, stream bars, line spacing and padding. The 1.x code and GPUI code were separate processes and used no installed profile.

The Chromium browser lab expanded a failed command, retried a missing output, opened its image and copied all 24 output lines plus standard error using a substituted clipboard (`histfinalA`). Live work folded, the agent panel followed the latest lines, and scrolling away preserved its earlier position across the next synthetic update (`histfinalB`). At 390 × 844 emulated in WebKit, a second successful read opened an image, and All chat changes increased 8 files to 9 and expanded a unified diff (`histwkphoneC`, `histwkphoneE`). Chromium at phone width opened Rail planner, followed its nested Ticket desk delegation and closed that panel with Escape while keeping the Work history and group expanded (`histphoneH`). The offline preview intercepted Escape in an earlier lab run, so the final lab passed it through to the panel. The last browser build replaced an unsupported arrow glyph in compaction and rename labels.

The lab validates actual GPUI controls against synthetic replies and recorded tool fixtures. It provides no evidence about live providers, remote authorization, transition timing on a physical phone, production feed anchoring, peak memory or rendering speed. The full workspace needs integrated journeys in addition to these module checks.
