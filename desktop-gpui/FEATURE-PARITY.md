# Feature parity

The behavior under test is Agent Studio 1.5.9 as present at `a77256d`. Each line covers both clients unless it names a platform. A test named in the reference column is a **requirement**, never evidence of a passing 2.0 check. [Trace index](REFERENCE.md) maps the complete suite, native command table and event vocabulary to the source. [Status](MIGRATION-STATUS.md) tracks the integrated branch and qualifications.

| State | Meaning |
| --- | --- |
| Pending | No integrated 2.0 path established |
| In progress | Some code or an experimental path exists. See the outstanding part in the last column |
| Implemented | Wired into the application, awaiting required tests |
| Tested | Specific checks passed for the scope recorded. Provider, device and visual coverage are separate |
| Visually verified | The specified rendered state was inspected against 1.x. This does not certify other states |
| Blocked | A named external dependency is required to verify or finish this item |

References below use module basenames under [src/lib](../src/lib), [components](../src/lib/components), [src-tauri/src](../src-tauri/src), [relay](../relay) and [tests](../tests). The [root page](../src/routes/+page.svelte) owns navigation and orchestrates the first four. Names in the spec column resolve to `tests/<name>.spec.ts` or a same-named unit test. Each section names dependencies shared by its rows.

## A. Lifecycle, persistence and domain

Depends on process isolation, stable identifiers and the portable v3 schema. See [Performance](../docs/PERFORMANCE.md) and [Diagnostics](../docs/DIAGNOSTICS.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| A01 | Desktop boots straight to chat with safe root, distinct installation and session, no live data fallback | main.rs, startup.rs, installation | installation | Tested | qa/workspace-native.mjs opened, closed and reopened a marked profile on a separate Windows desktop. Normal personal launch not used. |
| A02 | Load v1 and v2, migrate agent settings, backup before conversion, reject unsupported formats | domain, workspace_file.rs | domain, workspace | In progress | qa/domain.mjs matches v1 and v2 migrations and prompts, including Gemini model migration. Test backup through app. |
| A03 | v4 manifest, immutable chat files, patch staging, flush, replace, recover missing chat from checkpoint | chat_files.rs, workspace_file.rs, parts.rs | desktop-storage, saved-parts | In progress | Real v4 manifest, per-chat writes and saved run metadata checked after native close and restart. Host staged patch and lock tests. Power-loss injection pending. |
| A04 | Light projections, hydrate only active work, reconcile before saving, never erase unshown data | kept-work, light.rs, saved.rs | light-desktop, kept-work, light-store | In progress | Native worker loads light pages, hydrates active chat and restores kept messages in saves. domain/tests/state.rs and native reopening. Large UI round-trip still due. |
| A05 | Portable export with images, missing-file accounting, omit local credentials and private runtime data | transport, chat_images.rs | workspace, images | In progress | host/tests/journeys.rs exercises saved export. UI and error cases remain. |
| A06 | Read-only single chat and multi-chat transcripts, partial replies, multipart text, inert tools, no source mutation | domain, imports.rs | imports | In progress | transcript.rs projects Markdown and counts |
| A07 | CLI history import by account, Claude desktop organizations, Codex and Claude native continuation | imports, ImportChats, imports/ | imports | Pending | — |
| A08 | One running reply per chat, concurrent chats, independent cancellation, no lost order or stale events | activity, runner.rs, protocol.rs | concurrent-chats, activity | Tested | qa/workspace-native.mjs completed a second conversation alongside a held turn, then stopped just the first. Domain tests cover late events and simultaneous dispatch. |
| A09 | New run settings snapshot, stable identity, hidden-chat dispatch, final checkpoint, scoped errors | domain, transport, runner.rs | reply-turns, workspace | In progress | Settings and account frozen in domain::Run. GPUI process journeys matched connection and prompt after restart. Paired browsers received the host completion, verified on disk. Check hidden-chat dispatch. |
| A10 | Live feed reattach, replay deduplication, handle abandoned and interrupted runs without cancelling remote work | reply_feed.rs, domain | reload-keeps-replies, abandoned-replies | In progress | Host process tests exercise detached feeds. Windows GPUI retained a single held run across Ctrl+R and Settings reload, then steered it with the same run and app session. Test abandoned and interrupted remote runs. |
| A11 | Timing and usage revisions, saving paced by work, changed chat only, no whole workspace on hot paths | change-marks, chat-bytes, chat-snapshots | performance, performance-guards | Pending | — |
| A12 | Run error boundaries, child process failure, stalled requests, retry without duplicating side effects | panics.rs, calls.rs, window-answers | window-answers, window-health | In progress | Host process tests and native window [failure] then successful recovery. Watchdog and recovery UI pending. |
| A13 | New title and recognized folder icon generation, cancellation, fallbacks and deduplication | titles.rs, folder_icons.rs | folder-icons, workspace | Pending | — |
| A14 | Validate locations and account ownership before starting or restoring, persistent Standalone folders | standalone.rs, locations | standalone, locations | In progress | Fleet checks computer, provider and exact connection, host rejects wrong selection. Pending remote and WSL journeys. |
| A15 | Background work, Monitor state, inherited runs, idle waits and takeover without duplicate turns | background-work, monitored-chats, take_over.rs | background-work, monitored-chats, take-over | Pending | — |
| A16 | Inter-chat messages, spontaneous CLI reports, late arrivals, handoff and lifecycle | peer-replies, parked.rs | peer-replies | Pending | — |
| A17 | Typed events for all host records and unknown-compatible fields, replay-safe terminal state | activity, domain, protocol.rs | activity, replies | In progress | qa/domain.mjs compares 30 event kinds after each of 50 events to 1.x. Unknown extension preservation and stale events tested. Remaining invalid input and live coverage. |

## B. Providers and execution

Depends on A01, A08–A14 and the native command or relay route. See [Sessions](../docs/NATIVE-SESSIONS.md), [Context](../docs/CONTEXT.md) and [Shared context](../docs/SHARED-CONTEXT.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| B01 | CLI inspection, installation, availability, native executable resolution and login checks by profile | providers.rs, cli_queries.rs, FleetManager | installation, account-sign-in | In progress | Native CLI readiness and catalogs through installed logins for Codex, Claude Code and Gemini verified in isolated Windows GUI profiles. Fresh logins, installation and WSL pending. |
| B02 | Connections by computer and environment, create, manage, rename here or everywhere, disconnect safely | fleet, locations, AccountControls | workspace, federation | In progress | Connected UI includes account cards, rename, sign-in, models and usage. Windows screens captured. Remote creation and remaining management pending. |
| B03 | Account identities, automatic color allocation, custom color, merge changes and keep old clients working | account-colors, AccountMark | account-colors | Pending | — |
| B04 | Sign-in pages, callbacks, Claude code, remote device code, replace or cancel pending login | sign_in.rs, sign-in, ConnectionDialog | account-sign-in, remote-sign-in | Pending | — |
| B05 | Codex app-server initialize, thread start, turn input, tools, follow-up, resume, fork and interrupt | providers/codex_chat.rs, runner.rs | parked-processes, concurrent-chats | In progress | Three matching live Codex replies with app restart before the third, including reported usage. Also two synthetic accounts, a question, steering and cancellation. Native thread identity and fork UI pending. |
| B06 | Codex Persistent mode, rest, Up Next, peer messages and wakes from steering | persistent-mode, providers/up_next.rs | persistent-mode | In progress | Reasoning slider shows a demo stop |
| B07 | Codex goals set, pause, resume, clear and inline review targets, transitions and errors | codex-goals, GoalBar, providers/codex_goals.rs | codex-goals | Pending | — |
| B08 | Claude streaming JSON, hooks, interrupted controls, plan mode, native workflows and background SDK tools | providers.rs, providers/claude_settings.rs | claude-settings, hooks, work-features | In progress | Installed Claude Code reached a credit limit on the default model. The UI selected Haiku and completed three exact replies over two app starts. Verify hook, plan control and workflow behavior through UI. |
| B09 | Gemini ACP prompt and follow-up, thought, steering, cancellation, quota, plan artifact, forms and MCP | providers/gemini_acp.rs, providers/gemini_mcp.rs | gemini-acp | In progress | Three live Gemini ACP replies across a restart and two simulated ACP turns. Additional event coverage in host tests. Quota, steering and MCP need broader checks. |
| B10 | Provider-specific account isolation, shared settings and memory roots, retained transcripts | profiles.rs, linking.rs, retention.rs, shared_context.rs | claude-sharing, fleet | In progress | Isolated host CLI roots, single-writer guard and synthetic child. No real logins used. |
| B11 | Parked processes, native session reuse and invalidation, graceful close, retention and native session loss | pool.rs, providers/sessions.rs, leases.rs | parked-processes, reload-keeps-replies | Pending | — |
| B12 | Remember agent per computer, switch next reply on same agent and scope, preserve parked run and verified transcript | AccountChanges, domain, providers/sessions.rs | remembered-agent, reply-turns | In progress | Frozen reply owner checked through native UI tests across four accounts. Remaining mid-run and per-computer choices pending. |
| B13 | Per-connection model discovery, model defaults, reported mismatch, actual requested effort levels | models, models.rs, replies, reasoning | model-marks, reasoning, reroutes | In progress | Per-connection catalogs in opt-in QA, 10 Codex, 5 Claude and 3 Gemini options. The picker selected Haiku and retained it over a restart. Still check effort and reroute display. |
| B14 | Fast capability and switching, Claude fallback and thinking budget, apply only to next reply | claude-options, ChatInstructions | claude-fast-fallback, claude-settings | In progress | Demo adjusts playback rate only |
| B15 | Provider-specific and workspace instructions, no leakage to restricted title and usage queries | claude-instructions, codex-instructions | claude-instructions, codex-instructions | Pending | — |
| B16 | Structured output schema editor, validation, native response, failure, preserve exact JSON | structured-output, structured_output.rs | structured-output | Pending | — |
| B17 | Manual, automatic and idle compaction, defaults, actual threshold and prompt cache, preserve guidance | compaction, idle-compact, after_compaction.rs | compaction, idle-compact, auto-compact-defaults | Pending | — |
| B18 | Inventory with scope and stale response protection, instruction size warning, dismissal and truncation | context, ModelContext, instruction-size | instruction-size, context | Pending | — |
| B19 | Native instruction inspection on demand, local host binding only, transient and cleared on change | native_instructions.rs, NativeInstructions | native-instructions | Pending | — |
| B20 | Plugins and skills inspect, install, toggle, temporary roots, remove and trusted evaluation | plugins, plugins.rs, PluginManagement | plugins | Pending | — |
| B21 | MCP inventory, manage, OAuth, reconnect, callback, live toggles, scoped secrets, cancellation | mcp, mcp.rs, McpManagement | mcp | Pending | — |
| B22 | WSL discovery, installation, paths, selected computer, profile bridging and owned process cancellation | wsl.rs, lending.rs, locations | wsl-setup, federation | Pending | — |
| B23 | Sub-agent task and result, child messages and identity, calls, live status, model and resumptions | subagents, SubagentPanel, protocol/activity/subagents.rs | subagent-panel, subagent-detail | Pending | — |

## C. Conversation navigation and input

Depends on A, provider capability data and design primitives. See [Capabilities](../docs/CAPABILITIES.md), [Mobile](../docs/MOBILE.md) and [Design system](../docs/DESIGN-SYSTEM.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| C01 | Sidebar sections, counts, search in messages and names, collapse, resize, back and keyboard navigation | locations, SidebarResize, SidebarEmpty | workspace, chat-card | In progress | Active, History, scratch, search and conversation actions wired. A real arrow key resized the focused divider and its width survived Windows restart. Finish grouping and row navigation. |
| C02 | Group Active by computer and folder, History by app start and date, keep selections across tabs | app-sessions, locations | history-sessions | In progress | domain/tests/sync.rs checks app-session retention, archive and a pending automatic continuation. Grouping UI incomplete. |
| C03 | Move to History, select neighbor in folder, valid send restores, running guard, menu and touch delete | ConversationContextMenu, locations | move-to-history, history-sessions | In progress | Preview Archive action |
| C04 | Pins and snoozes, due cards, reminders, reset, deletion and sync | pins, snoozes | pins, snooze | In progress | Single preview pin |
| C05 | Drag, keyboard and long-press reordering of chats, pins, folders and computers with synced ranks | sidebar-order, reorder | reorder | Pending | — |
| C06 | Status priority, model print and account frame, pending and unread distinctions, running clock, limits | row-icon, chat-uses, finished-chats | sidebar-marks, finished-chats | In progress | Basic preview glyphs |
| C07 | Live marks, message wires, reservation and workflow wait status, motion and no idle work | sidebar-motion, MessageFlights | sidebar-motion, motion | Pending | — |
| C08 | Scratch chats retain draft settings, separate plus and per-folder shortcuts, discard and recover | drafts, locations | drafts, remembered-agent | In progress | New conversation has independent settings, draft and attachments. Native window exercised six separate chats. |
| C09 | Folder browser and direct navigation, breadcrumbs, hidden and recent, path errors and selected host | folders, FolderBrowser, folders.rs | folder-browser, standalone | In progress | GPUI folder browser uses list_folders on the selected environment. Test paths, keyboard and WSL still due. |
| C10 | Chat toolbar, overflow and settings preservation, keyboard and responsive pickers | ToolbarActions, ChoicePicker, ChatInstructions | composer-pickers, mobile-layout | In progress | Static toolbar choices |
| C11 | Reasoning slider, label collision, deliberate Persistent, keyboard Home and End, multiple scales | ChoiceSlider, ReasoningLevel | reasoning-slider, reasoning | In progress | reasoning.rs offline interaction |
| C12 | Editable composer, newline and send, undo, selection, growth, focus and collapsed phone toolbar | mobileViewport, composer in page | composer-growth, composer-rest, composer-stop | In progress | GPUI editor used for typing and sending through native window. WASM input replacement fix in vendor/gpui_platform_web. Expand editing coverage. |
| C13 | Local saved drafts with conflict-safe keys, restoration on focus and relaunch, no image bytes | drafts, drafts.rs | drafts, drafts-viewer | In progress | Windows restored text across restart. Both browsers recovered a text draft after HTTP 503 and sent once. File bytes remain in memory until Send on both targets. Test competing edits. |
| C14 | Queue, automatic dispatch on success, hold on error or stop, retrieve draft with metadata | queue, QueuedMessages in page | queue, queued-messages-viewer | In progress | Actual held Codex turn queued another message, switched chats, then cancelled back into a draft. Test automatic success and cross-device queues. |
| C15 | Steer current reply, pending and failed decisions, distinct bubbles, images and reply history | steering, providers/steering.rs | steering | In progress | Native GPUI steer ended a held process turn with a persisted steering record. Exercise rejection and remote ownership. |
| C16 | Slash shortcut and skill selection, keyboard completion, literal arguments, preserve failed commands | commands, ComposerCommands | commands | Pending | — |
| C17 | File and app mentions, identity, account-scoped discovery, stale completions, retry | mentions, mentions.rs | mentions | Pending | — |
| C18 | Template library CRUD, validation and stale edit, multiline repeated fields, preview and append | input-templates, InputTemplates | input-templates | In progress | Only example queries |
| C19 | Attach, drop and paste images, previews and removal, image-only turns, hash store, migration and sync | images, ImageAttachments, chat_images.rs | images, workspace | In progress | Native file picker on a private desktop, preview, image-only send, v4 bytes verified. Chromium and WebKit file input, paste, drop, preview and removal, duplicate-hash send and reload. Native clipboard, drag and legacy migration pending. |
| C20 | Branch checkout, stash and WIP, worktree starts, cancellation, room check, restore and remove | chat-worktrees, WorktreeDialog, worktrees/ | worktrees | Pending | — |
| C21 | Side-by-side runs, snapshot isolation, repetitions, sequential or parallel, compare, pick, apply and clean | comparisons, ComparisonView, worktrees.rs | comparisons | Pending | — |
| C22 | Fork history, inherited native turns, rewind and restore, retry, file Undo conflict and confirmation | forks, rewind, undo.rs | forks, rewind | Pending | — |
| C23 | Preserve per-chat place and panel, fresh versus read state, return focus after menu and dialog dismissal | chat-places, chat-recall, side-panels | chat-places, side-panels | In progress | Per-chat preview scroll and chart state |

## D. Rendering and conversation actions

Depends on A08, A17 and C10. See [Plans](../docs/PLAN-MODE.md), [Capabilities](../docs/CAPABILITIES.md) and [Screens](../docs/SCREENS.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| D01 | Virtual scrolling, stable range, pause on manual scroll, resize and switch, tail follow and send glide | virtual-space, seen-end, wheel-focus | chat-scroll, chat-follow, chat-end, chat-virtual-space | In progress | scroll.rs and chat.rs, preview-only range checks |
| D02 | Chat card, readable typography, welcome, timestamps and day dividers | MessageView, chat-days | chat-card, chat-days | In progress | Windows product UI compared with 1.x welcome. Composer geometry close, missing sidebar controls and pace details. Revised Claude text glyph. |
| D03 | Safe Markdown including tables, links, site icons, highlights and streaming fences | markdown, link-marks, site_icons.rs | markdown, site-icons | In progress | GPUI Markdown view |
| D04 | Code block Copy and correct local console Run, remote refusal, finish fence first, safe characters | code-blocks, console.rs | code-blocks | Pending | — |
| D05 | Text selection and clipboard across blocks, virtual rows and jumps, accessible navigation | MessageView, virtual-space | chat-scroll, window-scroll | In progress | GPUI selectable prose |
| D06 | Live activity and reasoning, progress, interim messages, disclosure grouping, clock and unconfirmed outcomes | activity, activity-groups, ToolActivity | live-activity, tool-progress, work-history | In progress | Synthetic CLI activity recorded and expandable. Full streamed Work history and large tool chains pending. |
| D07 | Tool input, output, result details and media on demand, calls and hooks, process working folder | tool-presentation, ToolResult, tool_output.rs | tool-output, hooks | Pending | — |
| D08 | File summaries, memory edits, revisioned hunks, inline and side by side diffs, paths and line counts | file-changes, FileChanges, DiffTable | file-changes | Pending | — |
| D09 | Pending questions and drafts, async and blocking, multiple fields, navigation, retry, cancellation and receipts | questions, question-drafts, QuestionForm | questions, question-drafts | In progress | Shared GPUI interview, transient drafting reducer, recall and exact-run receipt binding. Release tests, Windows inline and expanded question, leave and return, submission to synthetic Codex persisted Blue. See `forms-04.log`, `forms-in-02.log`. Paired Chromium and WebKit answered the same request in `paired-forms-02.log`. Asynchronous provider tools and live drafts still need journey evidence. |
| D10 | MCP elicitation, typed fields and validation, URL actions, decline, expiry, transient answers | elicitations, ElicitationForm | elicitations | In progress | Shared form entity, fetch on owning connection, typed validation, explicit URL handoff and private field state. Native `--forms` rejected empty input, recalled the edit and sent to synthetic Codex. No schema, prompt or field value in workspace. Remote form passed through local relay in both engines. URL and recovery paths need full journeys. |
| D11 | Build and Plan, progress updates, proposed plan, request changes, approve and implementation choices | plans, proposed-plans, PlanApproval, ImplementPlan | plan-mode, proposed-plans | In progress | Shared proposal and CTA, retained draft, mode transition, active Claude plan controls. Native `--plans` inspected revised text, implementation, rejection of incomplete plan and approval, decline and stop with actual GPUI and synthetic CLIs. See `plans-01.log`. Paired Chromium and WebKit switched to Build with draft preserved. Live Plan and Gemini still open. |
| D12 | Collapsed footer, elapsed and cumulative time, workflow and background controls, failed states | ReplyFooter, BackgroundWork, NativeWorkflowPanel | work-features, reply-turns | In progress | Expandable duration, usage and cumulative time in native and browser. Full costs, background controls, workflow links and failure parity still open. |
| D13 | Named HTML and SVG cards, explicit tool records, CSP, isolated panel, reload, source, download and revision | artifacts, artifact-records, ArtifactViewer | artifact-cards, csp | In progress | Only a trusted bundled chart |
| D14 | Auto-open behavior, no focus theft, panel versus modal, suppression on close, resize and remember scrolling | side-panels, page-scroll, PanelResize | artifact-opens, side-panels | In progress | Only demo panel |
| D15 | Published artifacts, Claude in-app browser profiles, session separation, retry and explicit external opening | published-artifacts, claude_pages.rs, ClaudePageViewer | published-artifacts, claude-pages | Pending | — |
| D16 | Interactive visuals, markers, theme, sandbox, responsive canvas and expansion | visualizations, VisualizationView, frame-look | visualizations | Pending | — |
| D17 | Sent files and groups, markers, viewport loading, full-screen viewer, original bytes and future kinds | sent-files, shown-files.svelte, FileViewer | sent-files, shown-files, file-viewer | In progress | qa/domain.mjs matches group migration for images, models, tables, audio and unknown MIME. Viewer pending. |
| D18 | Images, zoom, pan and fit, shared comparison gestures and free mode | image-zoom, CompareView, ViewedImage | compare-files, image-zoom | Pending | — |
| D19 | glTF, GLB, OBJ, STL, FBX, textures, animation, lighting, synchronized cameras and fallback views | model-viewer, model-scene, ModelStage | model-viewer, model-texture | Pending | — |
| D20 | CSV, TSV, XLSX grid, sheets and Markdown documents, video, audio, seek and playback | tables, TableGrid, DocumentView, VideoView, AudioView | tables, shown-files, file-viewer | Pending | — |
| D21 | Reusable screens, grouped tree, save and reopen, revisions, drag, context menus and host selection | screens, screen-groups, ScreenTree, screens.rs | screens, screen-groups, screens-viewer | Pending | — |
| D22 | Screen preview sandbox, restricted actions, MCP discovery and calls, job logs, cancellation and reload | screen-preview, ScreenJobs, screens/ | screens, screens-viewer | Pending | — |

## E. Synchronization and Viewer

Depends on A03, A08, B04 and strict ownership. See [Private workspaces](../docs/PRIVATE-WORKSPACES.md), [Computers](../docs/MULTI-COMPUTER.md), [Mobile](../docs/MOBILE.md) and [Notifications](../docs/NOTIFICATIONS.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| E01 | Same-origin sign-in before mounting, HttpOnly session, retry transient errors, sign-out, expiry and cross-tab invalidation | WorkspaceLogin, transport, sessions | private-workspaces, mobile | In progress | Two paired Windows browsers (Chromium and WebKit) exercised wrong key, correct key, restore after 503, sign-out, invalidation of a second tab and reload via actual GPUI. Test rotated keys and replacement server. |
| E02 | Desktop pair, persist through OS protection, identity binding, disconnect wins, verify server replacement | relay.rs, relay/credentials.rs | federation, private-workspaces | In progress | Desktop paired into disposable 1.x server in Windows GPUI. The real Credential Manager is deliberately bypassed in the isolated profile. Test replacement and restoration. |
| E03 | Workspace administration, single admin, member isolation, create, rename, rotate and disable, stale role | WorkspaceAdministration, workspaces | workspace-admin, relay-workspaces | Pending | — |
| E04 | CAS, revision-only polls, manifest, meta, partial reads, patch retries, initial sync and restart | incremental-sync, sync_state.rs, saved-state | first-sync, incremental-sync, relay-saved-state | In progress | relay-client/tests/sync.rs tests actual loopback relay. UI, long-running and recovery journeys pending. |
| E05 | Concurrent same-run changes, independent settings, true conflict copies, legacy omissions, deletion and stale checkpoints | sync, change-marks | viewer-sync-conflicts, sync | In progress | Per-chat replica and merge tests on synthetic data. Cross-device journeys pending. |
| E06 | Light authenticated IndexedDB cache, atomic saved and pending marks, per-chat hydration and cross-tab isolation | browser-store, browser-workspace, light-chats | viewer-storage, viewer-light-chats | In progress | IndexedDB cache and light-chat library. Browser runtime checks pending. |
| E07 | Remote jobs, presence, host claims, leases, checkpoints, cancellation, no offline replay or rerouting | transport, server, relay.rs | federation, relay | In progress | qa/workspace-native.mjs --paired passed in Chromium and WebKit against real 1.x relay. Each sent to the running desktop, checked persisted synthetic Codex result, then received desktop follow-up. Retry and cancellation cases pending. |
| E08 | Remote tool retrieval, model, context, folders, actions, remote sign-in controls and WSL host selection | transport, locations, server | screens-viewer, remote-sign-in, mobile | In progress | Each paired browser loaded models from a four-account desktop over the relay. Folder, login and file journeys pending. |
| E09 | Draft exchange, old-client fallback, concurrent edits and tombstones, blur and background flush | draft-exchange, relay/drafts | drafts-viewer, draft-exchange, relay-drafts | In progress | Both phone engines sent drafts to Windows, reloaded during an outage, restored and sent the draft once. Lower layers test versioning and acknowledgments. Blur/background flush and older servers need product checks. |
| E10 | Image upload, type and integrity validation, sync gating and old-client fallback | images, relay/images, chat_images.rs | images, relay | In progress | Real loopback relay. Before Send no PUT, then two distinct IDs and one original, rendered on host and both browsers after reload. Check failures, mixed-version peers and offline cache. |
| E11 | Install, standalone navigation, update, cache policy, safe offline launch, desktop download availability | InstallOptions, service-worker, downloads | mobile, downloads, service-worker | In progress | qa/install.mjs passed both desktop browsers. Installer failure/retry, missing file, synthetic download, simulated one-shot prompt and private request cache exclusion. Real installation, updates and iPhone still due. |
| E12 | Mobile drawer gestures, safe areas, rotation, software keyboard, paste, caret and touch inertia | drawerSwipe, mobileViewport | mobile-layout, mobile, drawerSwipe | In progress | Chromium and WebKit phone-sized Viewer, including paste, draft and attachment checks. Demo touch and viewport handlers. Verify scrolling and text entry on-device. |
| E13 | Mobile alert opt-in, subscription, session revocation, urgent delivery, badge, close stale alerts and route clicks | push, service-worker, PushNotifications | notifications, push, notification-worker | Pending | — |
| E14 | Foreground leases, read timestamps, unseen activity and cross-device deduplication | notifications, transport | pending-chats, notifications | Pending | — |
| E15 | Compare both installed PWAs on same physical iPhone, restore after lock, rotation, memory pressure and touch input | MOBILE.md, README.md | mobile | Blocked | Physical device and owner decision required |

## F. Workflows, reservations and resource management

Depends on A, B, D09, D21, E04 and E07. See [Workflows](../docs/WORKFLOWS.md), [Reservations](../docs/RESERVATIONS.md), [Comparisons](../docs/COMPARISONS.md) and [Worktrees](../docs/WORKTREES.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| F01 | Workflow mode, separate chat and agent defaults, convert from chat, graph and history, read-only run chats | WorkflowView, workflow-preferences, workflow-view | workflows | In progress | Workflow model, graph commands and document service in workflow-engine. UI being integrated. |
| F02 | Graph pan, zoom, fit, automatic layout, branches and joins, edges, edit, context menu, keyboard navigation | WorkflowCanvas, WorkflowInspector, workflow-layout | workflow-layout, workflows | In progress | Fixed preview pan and zoom |
| F03 | Static graph validation, trigger, condition, loop, merge, wait, set, notify, confirm, ask, end, template evaluation | workflow-model, workflow-engine, workflow-templates | workflow-engine, workflow-model, workflow-templates | Pending | — |
| F04 | Agent, message, read chat, screen, screen data and actions, command parameters, nested workflow, retries and errors | workflow-engine, workflow-tools | workflow-tools, workflow-followups | Pending | — |
| F05 | Manual, scheduled, chat, computer, webhook, workflow, usage reset and watch starts, hours and overlaps | workflow-schedule, workflow-triggers, workflow-watch | workflow-triggers, workflow-watch | Pending | — |
| F06 | Dynamic orchestrator and tasks, plans, spawning, waits, cross-host events, questions, follow-up and completion | workflow-mission, workflow-prompts | workflow-mission, workflow-followups | Pending | — |
| F07 | Persistent definitions, history, revision merge and tombstones, local versus relay store, driver lease and failover | workflow-store, workflow-merge, workflow_files.rs | workflow-store, workflow-relay, workflow-merge | In progress | workflow-engine/store, commands and service. Component tests in the relay worktree include v1 cross-read, 1003 events, segmented append recovery, two-device operations and rebinding. Product tests due. |
| F08 | Agent tools, deferred status replies, incoming calls, pause, resume, stop, account and offline waits, alerts | workflow-client.svelte, workflow_calls.rs | workflows, workflow-tools | Pending | — |
| F09 | Presets and review follow-ups, scoped keys and draft review approval | workflow-presets, workflow-usage | workflow-presets, workflow-followups | In progress | Review presets in workflow-engine. Product follow-ups not exercised. |
| F10 | CPU, RAM and GPU meters, visible sampling, separate app usage, detail, history and jobs | ResourceTracker, ResourcesDialog, resources.rs | resources, resource-usage | In progress | Live Windows process meters only |
| F11 | Reservation status, holds, measurement, scope, waits and history, turn persistence, safe program controls | pc-reservations, ReservationsDialog, reservations.rs | reservations, pc-reservations | Pending | — |
| F12 | Memory grants, build slots, leases, train, wait cards, running work and chat handover | reservations/, PcHoldCard, PcActiveCard | reservations, sidebar-marks | Pending | — |

## G. Usage, cost and time

Depends on B and the activity ledger. See [Usage](../docs/USAGE.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| G01 | Measured context, prompt cache, model-specific limits, sparse readings, staleness and per-device cache | usage, live-usage, usage-cache | agent-usage, live-usage, usage-cache | Pending | — |
| G02 | Pace by daily bands, trend arrows, scoped reset bars, budget, expanded usage and credit details | pace, QuotaBars, UsagePanel | pace, credits, shown-limits | Pending | — |
| G03 | Least-used account selection, per-computer participation and aggregate pool readings | account-balance, PoolUsage, NewChatSettings | account-balance | Pending | — |
| G04 | Limit reached, switch, automatic continuation after reset, cancellation, held and dismissed cards, stale merges | usage-limits, auto-continue, limit-resets | usage-limits, usage-limits-viewer, auto-continue | Pending | — |
| G05 | Token and cost accounting by reply, session deltas, credits and unknowns, actual parent versus child usage | spend, claude-costs, codex_usage.rs | chat-spend, spend, claude-costs | Pending | — |
| G06 | Estimated limit share per reply, working-time weighting, period rates, off-thread incremental analysis | limit-use, limit-thread, limit-replies | limit-use | Pending | — |
| G07 | Cost report period and comparison, account and model filters, columns, hour heatmap and accessible values | CostReport, cost-report | cost-report | Pending | — |
| G08 | Time report, ledger, timeline, steps, waits, child work, longest calls, unknown gaps and copy | time-report, time-spent, protocol/time_spent.rs | time-report | Pending | — |

## H. Appearance and platform

Depends on shared primitives and platform adapters. See [Design](../docs/DESIGN-SYSTEM.md), [Background](../docs/BACKGROUND.md), [Windows](../docs/WINDOWS-STARTUP.md) and [Updates](../docs/UPDATES.md).

| ID | Required behavior | Reference | Specs | State | 2.0 evidence or gap |
| --- | --- | --- | --- | --- | --- |
| H01 | Brand, surfaces, typography, spacing, icons and prints, compact geometry, hover and press, overlays, shadows | theme.css, styles.css, BrandMark, ModelIcon | appearance, model-marks | In progress | Partial preview palette and Geist |
| H02 | Dark, Light, System, built-ins, custom contrast, theme import, export and persistence | themes, AppearanceSettings, ThemePicker | themes, appearance-settings | In progress | 1.x appearance fixture and Rust theme derivation in 97d18e2. Rendering and settings integration pending. |
| H03 | Font roles and families, installed discovery, sizing, spacing, code ligatures, widths, zoom and corners | fonts, appearance.svelte, appearance.rs | fonts, appearance | In progress | Optional font assets committed, theme and device integration pending. |
| H04 | Motion and reduced motion, fade, glide, sidebar states and keyboard and touch feedback | sidebar-motion, dialog-backdrop | motion, sidebar-motion | In progress | Preview animations preference |
| H05 | High DPI, compact layout, fold and resize, keyboard focus, assistive labels, escape and context menus | ChoicePicker, PanelResize, styles.css | mobile-layout, composer-pickers, chat-card | In progress | 150% Windows display scale, focus, resize, Ctrl+R and a keyboard-operated divider exercised. More keyboard, accessibility and touch checks remain. |
| H06 | Settings navigation, Connections and report pages, per-device settings, retain draft, version and About | SettingsPage, AboutSettings | about, workspace | In progress | Main Settings page includes the Appearance card, desktop Background and About. Confirmed draft survives moving between views. Other sections, reports and changelog pending. |
| H07 | Native title bar, drag, minimum size, fullscreen and window controls, second launch, startup recovery | WindowTitlebar, startup.rs, window_recovery.rs | background, window-health | In progress | Duplicate process restored existing HWND then exited without opening a second writer. Size, reopen and normal close verified. Further recovery and window placement checks needed. |
| H08 | Tray background operation, reopen, quit, reload without ending replies and safe process ownership | tray.rs, reload_key.rs, BackgroundSettings | background, reload-keeps-replies | In progress | Shell connected, tray events, preferences and watchdog. 20 service tests, Windows GPUI reload and second-instance activation passed. Fixture deliberately denied visible tray registration. Explorer and visible tray behavior unverified. |
| H09 | Shutdown watch, busy and wait sources, cancel, countdown, awake state and dry-run enforcement in tests | shutdown-watch, shutdown.rs, ShutdownCountdown | shutdown-watch | Pending | — |
| H10 | Desktop alerts, mute, chime, pending badge, click-through and receipt deduplication | notifications.rs, badges.rs, DesktopNotifications | desktop-notifications, notifications | Pending | — |
| H11 | Diagnostics, panic details, watchdog, memory pressure, recovery, process isolation and platform failures | watchdog.rs, window_health.rs, memory.rs | window-health, window-answers | In progress | Platform heartbeats, attached window checks, local reports, host panic capture. QA guard prevents real dumps. Test worker recovery, unresponsive host and memory pressure. |
| H12 | Packaging assets and independent build, signed updater compatibility, release channels, CLI updater and About | updates.rs, cli_updates.rs, AboutSettings | app-updates, cli-updates, release | Pending | No installation, updater mutation, publishing or deployment |
| H13 | Native and browser CPU, GPU, memory, frame, stream, idle, background, launch and regression budgets | PERFORMANCE.md, tests/large-workspace.ts | performance, performance-guards | In progress | [Initial reserved samples](BASELINES.md) include 1.x Svelte browser and 2.0 previews. Matched final series outstanding. |
