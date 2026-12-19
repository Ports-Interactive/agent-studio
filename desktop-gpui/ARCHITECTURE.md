# Architecture and integration contracts

This document describes the intended boundaries. [Status](MIGRATION-STATUS.md) and [parity](FEATURE-PARITY.md) identify which parts are already in use.

## Processes and ownership

| Boundary | Owns | Never owns |
| --- | --- | --- |
| Shared Rust domain | Conversation and message identity, settings, ordered events, commands, job state, portable JSON, merge decisions and derived state | GPUI entities, webviews, account secrets or blocking IO |
| Native host (`host/`) | Provider processes, profile isolation, 1.x host commands, filesystem reads and writes, session registry, jobs and local services | UI, browser cookies or a renderer |
| Rust relay client (`relay-client/`) | Pairing, revision and manifest polling, replicas, conflict handling, draft exchange, heartbeat, routing and remote jobs | Provider login, choosing a substitute computer, starting browser jobs locally |
| GPUI view state | Window focus and input, active view, local presentation, scrolling and reusable controls | Reading paths supplied by prose, decoding raw CLI output, shared credentials |
| Platform adapters | Windows window integration, clipboard and native dialogs, web canvas, same-origin fetch, IndexedDB, service worker, web input and safe areas | Separate implementations of conversation rules |
| Unprivileged content | HTML artifacts, visuals, screens and media that require browser APIs | Shell navigation, arbitrary IPC, provider auth or access to application data |

### Source of truth

The 1.x product at `57c0ac4` defines the behavior. `src/lib/domain.ts` and its imported schemas describe the portable form. `src/lib/replies.ts` and the page's event handlers describe ordering and transitions. `src-tauri/src/protocol.rs` and the provider adapters are the producer. The relay and desktop store have different disk formats from the portable workspace. Keep those distinctions explicit. A parser must retain unknown compatible fields when updating a saved message. An invalid save must fail visibly without replacing previous data.

GPUI is the primary renderer on both targets. Keep and improve the preview's list state, virtual measurement, immediate input handling, window resources and rendering helpers. The catalog and example graph are demonstrations only. No production command reaches them on failure or when providers are missing. An explicitly opened transcript is inert, independent of active jobs and credentials.

### Provider event admission

All three external event paths (the native CLI bridge, relay observation and the host service) call `Event::from_wire` before buffering or applying a new event. The domain crate validates the portable records in place. Shape tables live under `domain/src/events/wire/`. After changing the corresponding 1.x schema, regenerate them with `node qa/event-shapes.mjs --write` in this directory and review the changes. Custom rules including hunk lengths, question identifiers, file types and transient fields are explicit in `wire.rs`. The application has no runtime schema generator or TypeScript dependency. Validation of a new event does not project previously saved chats onto a narrower schema.

`node qa/domain.mjs` checks the generated shapes against the source, compares mutated payloads with the 1.x parsers and compares the resulting message after each replay step. Keep valid and malformed examples in `qa/event-validation.mjs`. A matching replay does not establish that a live provider emits the entire tested grammar.

### Turn flow

1. Take a consistent snapshot of the selected computer, environment, connection, folder, model and next-turn settings. Verify the exact connection. Refuse stale selection, unavailable models and offline routes without clearing input or restoring a History chat.
2. Use stable UUIDs for conversation, user and assistant messages, run and queued inputs. Bind one live run to a conversation. A queued send and a steer are different commands. Retain the initiating route across later picker edits. Persist the user turn before dispatch.
3. The host receives a structured command and request, with prompts in the provider's stdin protocol. Commands and event streams are framed and associated with the originating request. Large records stay off the window thread. Windows keeps the host's process lifetime independent of a particular view. A browser uses the corresponding authenticated relay job.
4. Apply events by chat and run identity. Text is cumulative and may restart. Tools, reasoning and other records replace only older revisions of the same identity. Preserve order, completed actions and partial content. Never present a background task's report as a second user request. Coalesce render notifications and paced writes without dropping events.
5. Settle terminal statuses once, preserving errors and pending decisions. After successful completion dispatch only the next eligible queued message in that chat. Failure and stop hold pending messages. Upon recovery follow verified live runs and interrupt only orphaned runs this host owns.

### Data and trust

- A desktop profile uses a new private root and a marker. No default path points at the installed app. Reject an unmarked existing installation. Never connect the test provider environment to real home directories, credentials, WSL distributions or installed workspace state.
- Keep v3 logical workspace metadata and per-chat v4 files. Use the original commit sequence of flushed new chat files, atomic index replacement and cleanup. Patches name changed chats and the current order. Work that a light projection omitted must be reattached before a destructive edit, fork or export. Keep appearance and drafts apart from synced conversation data.
- Resolve remote work by installation, environment, connection and conversation identity. Request only the revision when idle and only changed records when necessary. Compare against the saved baseline, with explicit conflict copies. A browser session uses an HttpOnly cookie. No persistent browser key, privileged app HTML or cached private API responses. Session loss must invalidate pending operations before drawing another workspace.
- Treat imported text, Markdown, agent output, local files and remote pages as untrusted. A result comes from the owning host through an identified run and call. New HTML uses isolated, content-specific policies and never inherits provider or application privileges. Executable actions must be explicit user actions or authenticated provider tools within the intended capability.
- Stage tests in fresh roots under ignored artifacts. Host authentication, browser verification and trust of an input are independent. No real providers, production endpoints, external messages, release operations or destructive power actions in automated checks.

### Browser presentation

GPUI paints one wgpu scene. Input, safe areas, IME and resize observers follow the visible canvas. Windows WebKit's GL path keeps a detached drawing surface, presenting through the visible bitmap renderer so that resizing preserves both the GL resources and the final frame. It coalesces in-flight transfers. See [the platform patch](vendor/gpui_platform_web/PATCHES.md) and [the unmodified rotation checks](src/scroll/README.md). iOS and other engines draw directly.

### Scheduling and measurement

The native process keeps a single controller per installation. A normal GPUI reload rebuilds the editors while their controller and run feeds remain attached. The request carries `preserveFeeds` so it cannot detach another subscriber or cancel active management tasks. Whole-controller recovery still lists live runs and follows their retained events. The [platform shell](platform/README.md) owns desktop activation, tray, badges and responsiveness checks. Storage and shell workers shut down after the closing view acknowledges saves. [Device preferences](DEVICE-PREFERENCES.md) and appearance stay separate from workspace metadata.

Unsent images remain in the current device's memory. A prompt references the original bytes by hash only after storage verifies the digest. The send path checks the owning draft, account settings and run again after storage returns. The GPUI view retains originals for the current virtual rows, unsent drafts and active preview. Native checksums, decoding and file reads run on workers.

Large reads, parsing, saving, process startup, system calls and network requests run on workers or asynchronous browser services. Avoid cloning all chats to send, save or render one. Keep counts and indices by id, cache only presentation and derived data, and maintain a stable viewport anchor for paused readers. Bind platform-specific dependencies behind target checks. Service workers cache public assets, never state. Keep device and network conditions with every performance claim.
