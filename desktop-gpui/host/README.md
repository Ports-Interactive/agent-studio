# Native services for Agent Studio 2.0

The desktop links this crate as a native-only path dependency. The GPUI WebAssembly build uses the relay transport. Keep both transports on the v3 workspace schema and the RunEvent JSON format.

## How it works

The window starts its own executable as a child in an explicit profile. No Tauri or WebView runtime is involved. The child owns the Tokio runtime, save queue, installation data, provider processes, sign-in state, reservation broker, MCP sessions, worktree records, local workflow files, screen jobs and relay connection. Process isolation allows changing the CLI home and executable search path without mutating a GPUI thread's environment. A Windows lock or Unix advisory lock remains open for the lifetime of this writer.

The build imports the Rust service modules directly from this checkout's src-tauri/src. It also imports the embedded shell scripts, agent guidance, icon catalog, notification sound and fixed artifact bootstrap. The 1.x sources are read-only. The projection in build.rs uses the registered command paths and Rust signatures to generate the dispatch table in Cargo's build output. Changed argument types are checked when the corresponding production functions compile. A missing registration target, unrecognized raw response or changed isolation hook stops the build.

The compatibility boundary is narrow. Calls obtain shared service state from the child, validated arguments from Serde and an event channel scoped to the request. File, process and network work stays in the host. Serialization, request writes and response reads run on worker threads. Storage calls reach a single FIFO queue. Other calls can run concurrently, including cancellation and steering while a run waits for input. The child supports replay through live_runs and follow_run. Dropping the last Client closes its input and cleans up owned work.

When a caller already holds the serialized request, pass its UTF-8 bytes through Client::request_json(command, bytes). The writer validates it before sending. Raw workspace patches, staged chats, checkpoints and relay requests pass as JSON bytes to the same 1.x body handlers, without building and copying a second conversation tree. The four chat readers likewise return raw JSON through the pipe. Both client methods return the same replies. Multiline JSON and escaped control characters are preserved. Older byte-array arguments still work.

## Recovery

A separate lease in the desktop keeps the profile exclusive even if the child exits. Every unfinished call receives an error and the old event streams disconnect. A worker may explicitly call `client.reconnect(installation_id)` after that signal. It validates the original profile mode and installation, reopens the local file index, and returns a fresh event stream. Existing client clones share the new endpoint after success. Keep the editor, dirty revisions and draft text in the controller. Commit the current pending patch once the old save callbacks have resolved. Never resubmit a turn or a tool invocation to compensate for a missing acknowledgement.

Use `client.port()` before preparing a turn off-thread, or when a subscription must accompany its matching request. The port stays bound to one process. Once that process stops, even a delayed call on the port fails. `pending_calls()` supplies method names and elapsed times for local watchdog diagnostics without exposing arguments.

`node host/verify.mjs` includes a disposable recovery journey. It verifies a caught panic and its diagnostic, a stalled request beside a responsive call, loss of a save acknowledgement after the write, alternate writer exclusion, rejection of missing and mismatched identities, a failed retry, lost completion after one synthetic CLI turn and a final clean reopen. Fault markers require an explicit fixture directory and the separate .studio-recovery marker at initialization.

An abrupt window exit can precede its child finishing an active disk write. The next window takes the exclusive desktop lease, and its child waits for the retiring child’s handover lock on the startup worker. Both the desktop lease and the independent host writer lock still refuse simultaneous writers. An unresponsive save cannot block the in-memory app session used to restore a view.

On Windows the desktop and its service use the existing `memory::Patient` allocator. Both collect refused allocation waits on their normal status checks, following the 1.x `memoryWait` report schema. GPUI panic reports retain the source location and omit the panic payload. The child retains the existing independent command panic boundary. The allocator tests use synthetic refusals, and reporting tests use synthetic readings or a caught panic in a disposable process. They do not force system-wide memory pressure.

## Window integration

Call desktop_profile() once on the startup worker before opening device preferences. An absolute STUDIO_GPUI_PROFILE always wins, including in QA. Windows defaults to the unredirected LocalAppData Known Folder under AgentStudio2/profile. Other systems use XDG_DATA_HOME or HOME/.local/share with the same suffix. This resolver refuses a populated foreign profile. The Windows storage probe runs before reading the marker and again before writing.

The --check-startup helper performs only the physical directory check and exits with status 0 or 1. It neither creates an identity nor initializes the host. A positive check can leave a previously missing empty directory. Run this check only against a designated test profile in QA.

1. At the beginning of native main, return when studio_host::run_helper() returns true. It also dispatches the Codex gate and Gemini WSL relay helpers.
2. On a worker, create a Client with Client::start(root) or Client::start_with_cli_dir(root, directory) for QA. Both take borrowed Path values. An error is final for this profile choice. Never fall back to an installed workspace or another account.
3. Subscribe once with client.events() for app-wide (name, value) events. Drive a worker receiving from client.request(command, args). Each Reply::Event contains a 1.x RunEvent, with its lowercase kind and original fields. A single Reply::Done contains the command result or an error. Dispatch events to the UI on its executor.
4. Save before sending. A provider command sees the fleet saved in the workspace. An isolated connection has profile set to "isolated" and sharedContext set to "none" when sharing is off. Its environmentId names get_installation's id. Pass the exact connectionId to detection, sign-in, usage, model discovery and run_agent.
5. When replacing a disconnected controller, send native_reload, read app_session and follow live_runs. If GPUI is only rebuilding its views, send native_reload with {"preserveFeeds":true} and read app_session. Keep the original event receivers, pending plugin tasks and MCP operations. Both paths record the previous chat. On visibility or open chat changes send native_window with visible and optional chat. On quit, call client.shutdown() on a worker and wait for it before opening the same profile again.

The COMMANDS constant lists the 107 imported handlers. Use the argument names and response shapes of the corresponding 1.x commands in src/lib/transport.ts, with these adaptations.

| Operation | Contract |
| --- | --- |
| open_workspace, read_workspace_chats, read_saved_chats | Open as fresh, whole or parts. Read by ids. The response is parsed JSON. Light reads retain kept message ids for restore. |
| save_workspace, save_workspace_patch | Whole v3 workspace or a patch with index, order, upsert and optional staged and restore. stage_workspace_chats sends save and upsert first. |
| open_sync_state, read_sync_state_chats, read_checkpoint_chats, close_sync_state, save_sync_state | Checkpoint reads also return parsed JSON. The write takes value and optional order, upsert or staged. |
| store_chat_image, read_chat_image, read_tool_output_model_file | Write image bytes as one base64 string or byte array. Binary responses are base64 strings. |
| save_artifact, export_workspace | Explicit native downloads use the Windows Known Folder, macOS Downloads or Linux XDG download directory. Fixture downloads stay inside the profile's exports directory. Installed-CLI verification rejects both commands. |
| native_resource | Arguments are scheme, path and optional range. The three private resource schemes studio-artifact, studio-image and studio-file return status, headers and base64 body. Preserve headers including CSP and Content-Range. The static artifact_response(path) is also available locally. |
| run_agent | Pass request and connectionId, optionally job for relay jobs. The client's channel takes the place of onEvent. Use cancel_run with runId to stop. Leaving a chat alone keeps its response active. |
| native_window, native_reload | Host-specific lifecycle commands. Notification clicks emit studio-show-window followed by studio-notification-open. |
| app_update_status, check_app_update, set_app_update_channel, install_app_update | Client-side commands handled by [studio-updates](../updates/README.md). Set the channel through {"channel":"beta"} or {"channel":"stable"}. Install with {"relaunch":true} for Restart or {"relaunch":false} on an idle quit. Both operations require a ready package. Status events use studio-app-update. |

## Isolation and limits

- Select a new empty directory or a previously initialized 2.0 profile whose .studio-gpui marker contains agent-studio/2. A populated unmarked directory is refused. The root contains workspace.json, its per-chat files, drafts.json, installation.json, home, isolated account profiles and the remaining 1.x local data. Use only a trusted profile. This isolates storage and process settings. User-selected project folders, downloads, commands and tools still access their chosen locations.
- Each workspace is bound to the mode selected when the writer first opens it. A .studio-qa profile only opens with Client::start_with_cli_dir. A .studio-native profile only opens with Client::start. A .studio-installed-clis profile only opens with the explicit opt-in below. Reopening a fixture cannot silently launch an installed CLI.
- The child starts with an allowlist of operating-system variables, fresh HOME, USERPROFILE, APPDATA, LOCALAPPDATA, CODEX_HOME, CLAUDE_CONFIG_DIR and temporary directories under the profile. No inherited provider secrets or session settings. The profile path namespaces local pairing and WSL state. Moving a profile requires re-pairing.
- Session and Undo identities retain 1.x serialized object key order. GPUI can turn on serde_json's preserve_order through dependency unification. The projection sorts only the three JSON identity objects recursively. It leaves typed prompt, instruction and message serialization intact. A Windows journey wrote a genuine checkpoint with the standalone host and restored it in the integrated desktop. The same test refused a newer on-disk edit and succeeded after the fixture restored the recorded contents.
- The folder browser alone uses the desktop user's Home for Home and Quick access. Windows resolves the Profile known folder on a listing request. Unix supplies the desktop Home through a helper argument, outside provider environments. A fixture can list only plain directories inside its own marked profile and starts at its synthetic home. Installed CLI verification disallows folder browsing.
- Top-level data entries and the ancestors of account directories must be ordinary files or directories. Separate context sharing can still link individual settings inside an account. Codex uses file-backed CLI login storage for both the scoped computer default and each isolated account. Synthetic QA restricts child executable search to the fixture directory and operating-system tools.
- Resource and reservation readings count the parent GPUI process and its child processes as well as the service process. An explicit chat owner still wins. These are the same resource commands as in 1.x. A performance comparison requires a separate reserved run.
- The QA constructor accepts one directory of trusted disposable executables. Missing CLIs stay unavailable. It blocks managed WSL account resolution, updater commands, relay pairing and requests, image uploads, external site icons, OS power commands, external consoles and desktop notifications. Windows shared-file linking uses the profile's ordinary permissions. If permission is missing, keep reference sharing or enable Developer Mode. The installed app's UAC helper is unavailable here.
- On Windows only, explicitly staging the journeys executable as `wsl-fixture.exe` in that directory permits three commands to use the absolute fixture path. They are discovery, CLI inventory, and installation. The task-local override never grants access to another request, folder, provider or remote shell. Missing test programs cannot search PATH. The fixture parses the wire arguments and acknowledges a synthetic installation with a profile-local marker. It never evaluates the installer script or starts a distribution. Real WSL sign-in, live installer behavior and process-tree cancellation still need an authorized test distribution.
- The GPUI owner implements window/tray behavior, badges, web content surfaces, window diagnostics, restart and update UI. The old window entry point, WebView lifecycle, Tauri updater and elevated installed-profile startup stay outside this native adapter.
- Eligible installed releases run their signed updater in the desktop process. The private helper still owns its own provider environment. The updater never starts for a named STUDIO_GPUI_PROFILE, explicit CLI fixtures or terminal verification, server mode, unbundled executables, or a development version. Status and Check return unavailable in those modes. Install and channel changes fail without writing preferences or contacting any service.
- The CLI updater follows the same installed-release eligibility as the application. The helper verifies the profile after locking it and uses the existing per-provider settings file, events and schedule. It preserves Claude Code’s DISABLE_AUTOUPDATER policy. The first automatic check follows one minute after startup. An explicit check uses the 1.x check-and-update command. Ordinary QA and terminal verification refuse CLI updater commands.
- The updater journey uses a fresh QA profile with the explicit selector `.studio-cli-updates` in its private fixture directory. Only that test path exercises the normal local settings file, check command and status stream with synthetic outcomes. The host stops before any CLI, network or WSL access, even when the selector disappears mid-command. No other method may enable a real check on a QA profile.
- Save and publish pending changes before requesting installation. The client queues preparation behind saves, refuses local activity, prevents new replies and screen actions, then releases parked CLIs and retires MCP sessions. A failed installation reopens admission and keeps the screen service available. Wait for a successful explicit install response before quitting to restart. Client.shutdown() alone only stops the worker.
- Real providers, paid model turns, credentials, OS prompts, physical devices and production relay access are outside synthetic QA. Running an inherited unit test or an emulated CLI does not verify them.

## Opt-in verification with installed providers

Client::start_with_installed_clis(root) selects a separate, explicitly authorized test workspace. This can consume paid quota. Open a new empty profile before creating any window data in it. Never fall back to this method when the ordinary profile or a QA fixture fails.

1. On a fresh profile only, call prepare_installed_workspace with {"providers":["codex","claude","gemini"]} or a subset. A second call refuses to replace the saved data. The command returns the saved v3 workspace with locally generated IDs, generic display names, profile "existing" and no prior messages. Opening a profile and preparing the fleet launch no provider.
2. Use preferences.connectionByProvider[provider] for the connectionId on detect_connection, list_models, read_usage and run_agent. Select a Standalone chat by omitting location. Continue using the same conversationId, messages and lastReply. The ordinary save queue, drafts, image attachments, cancellation, steering, reloading and follow_run remain available.
3. Reopen only through this same constructor. Load the saved workspace in the usual way. Startup, sign-in/out, account changes through the CLI, updating, importing sessions, WSL, relay, external opening, power controls, desktop notifications, user-selected project paths and workflow execution are excluded from this verification route.

The host stays in its private home. Each authorized provider process receives the operating system user's default home after the host removes API keys and provider directory overrides from its inherited environment. The CLI resolves and manages its own terminal login, including any automatic refresh, cache and new session records. The application never reads or copies those credentials. The native session registry stays in the test profile. Claude retains its normal shutdown grace while its CLI holds the renewal lock.

For this verification mode, Codex receives a read-only sandbox, no shell or dynamic tools, and disabled live search. Claude receives safe mode, disabled hooks and no tools. Gemini uses the conversation-only agent and deny-all hooks in its Standalone directory, Plan mode and no Studio MCP servers. The host rejects ACP permission requests. CLI update and telemetry opt-outs are supplied. The CLI remains responsible for respecting its own switches. These controls do not sandbox a third-party executable. Use trusted installations and synthetic messages.

The synthetic suite verifies this path with a second isolated process whose home, search path and all three executable images are test-owned. It checks the mode boundary, account and provider selection, blocked commands, process environment, CLI flags, stdin, responses and resume after restart without contacting a provider.

## Checks

From the repository root run the following on Windows.

```powershell
node desktop-gpui/host/verify.mjs
```

This runs formatting, Clippy with warnings as errors, compiles the original service tests and runs them with a clean environment and temporary home. Keep fixture directories outside a repository. The context and worktree tests intentionally search ancestors for project files. On Windows, `node host/tests/desktop-opt-in.mjs --previews` from `desktop-gpui` renders eight revisions with the installed headless browser. It uses a fresh synthetic home and a separate disposable browser profile for each revision. It checks all 32 PNG signatures, viewport dimensions and distinct images per revision. The upstream opt-in tests remain opt-in. The ordinary Windows Credential Manager round-trip test also requires a disposable OS account and is compiled but excluded from this local invocation.

On Windows the runner uses the checkout drive root when the OS disk differs or TEMP points into a Git checkout. Running tests under the checkout made project context discovery find extra instructions and made the worktree tests mistake a temporary directory for an existing checkout. GIT_CEILING_DIRECTORIES cannot change direct filesystem discovery. Set STUDIO_HOST_QA_TEMP to another disposable parent folder outside a repository if needed. The runner also resolves the abbreviated 8.3 paths Windows sometimes returns for TEMP before creating a QA profile.

The journeys executable launches actual helper processes. Its disposable provider binaries speak synthetic JSONL over real pipes. To stage the same fixtures for an isolated window test, invoke the built journeys executable with --stage and an empty directory. Use Client::start_with_cli_dir pointing at it. The test executables are never linked into the desktop.

## History QA

Use a fresh directory for each run.

```powershell
node desktop-gpui/host/history.mjs artifacts/qa/history
```

The script creates a marked disposable profile, project, synthetic provider executables and history.json under the chosen directory. The file names the QA paths and test IDs. Open profile and cli through Client::start_with_cli_dir. The Season notes chat contains two turns, a stored image and a real host checkpoint from the synthetic Codex file-change event. Undo restores fruit.txt and removes leaf.txt in profile/projects/Revise. The fixture will never undo files in an existing project.

Import chats reads the Claude QA JSONL transcript Pear harvest and the two-page Codex QA thread Prune pear trees. The Codex fixture needs a sessions directory, even when its thread listing comes from a protocol stub. The host skips the CLI entirely if both sessions and archived_sessions are missing. The fixture supplies one image inside the project and a second valid PNG in the profile root. Only the first may be imported. No OS desktop catalog is consulted in QA. The ordinary private host retains the original desktop catalog behavior within its scoped home.

The journeys target accepts --check-history to exercise this route in isolation. It validates event conversion, image reads, steering, continuation from the Claude transcript while keeping the original intact, a changed-account refusal, invalid checkpoint and later-edit refusals, repeat Undo and restart. The full verification includes this journey. Browser access to histories is limited to synced conversations. The installed CLI test profile cannot request imports or Undo.

## Window QA fixtures

To initialize both an isolated workspace and the CLI directory, run this from the repository root. Choose a fresh destination on each run.

~~~powershell
node desktop-gpui/host/fixture.mjs artifacts/qa/native-host
~~~

The script refuses a nonempty destination, saves and reloads the v3 workspace through the host, verifies each connection, then prints a JSON object with absolute profile and cli paths, connection IDs and discovered models. Use those two paths with Client::start_with_cli_dir. A synthetic local computer has two independent accounts named Codex QA and Codex secondary, no shared context and no conversations. Codex QA starts selected on fixture at medium reasoning. The second catalog page provides fixture-2. Low, medium, high, Persistent and Fast are available on fixture. The CLI reports synthetic usage of 42% in its five-hour window and 24% in the weekly one.

In Codex chats a normal prompt replies with Codex answer. These extra scenarios exercise the production event handlers. Only the separate test executables recognize them.

| Prompt | Expected behavior |
| --- | --- |
| [hold] | Reports Waiting for input and waits for steering or interruption. |
| [plan] | In Plan mode, streams a draft, replaces it with a complete two-step proposal and finishes without a separate answer. |
| [partial-plan] | In Plan mode, streams a draft and ends without a complete plan or answer. The real adapter reports an error. |
| [question] | Requests a color. Choose Blue. |
| [form] | Requests a project through MCP elicitation. Enter Horizon. |
| [workflow] | Calls workflow_list and waits for the window to respond. |
| [visual] | Publishes an inline interactive visualization twice with the same ID, using the second revision for the final answer. |
| [artifact] | Creates an interactive self-contained Atlas page in the test home and shows it through show_artifact. |
| [screen] | Saves Locations in Maps / Cities with a button that runs a named action and saves a counter. |
| [files] | Sends a PNG, Markdown document, CSV table and OBJ model in one group. |
| [compare] | Sends two PNG files labelled Before and After in a comparison. |
| [models] | Compares two different OBJ meshes. |
| [failure] | Ends the turn with a provider failure. |
| /compact | Use the manual compaction action on a bound chat. The fixture sends completion markers. |

The local sign-in fixture waits until cancelled. The remote device-code fixture sends an in-process completion. The host refuses external browser launches in QA. These are protocol tests and never authenticate a real account.

Claude QA reports an authenticated synthetic account, resolves the Opus, Sonnet, Fable and Haiku aliases to version 5 and reports 14.5% usage over five hours and 37% over a week. Its sign-in accepts test#test-state. A normal turn replies with Claude answer. The [hold] and /compact cases above are supported. In Plan mode [approval] issues a parent ExitPlanMode request for the complete proposal. Approve replies with Plan approved. Decline asks for feedback. Stop cancels the pending decision.

Gemini QA runs the Antigravity CLI fixture. It offers Gemini 4 Neon and Carbon at low, medium and high reasoning, with 25% usage over five hours and 50% weekly. It replies with Gemini answer. Use [hold] to steer or stop, or [form] to select Blue. The fixture reports its selected account as connected. Terminal sign-in is disabled in QA.

## Git QA

After fixture.mjs, seed the new disposable profile once.

```powershell
node desktop-gpui/host/project.mjs artifacts/qa/native-host/profile
```

The script prints JSON. Tests can also `await createProject(profile)` from `host/project.mjs`. `path` is Orchard. `subfolder` is Orchard/app. `empty` has no Git repository. `folder` is a separate worktree destination. The current branch `main` has Pear in app/fruit.txt and `feature/apricot` has Apricot. The working copy has Peach in the same place plus untracked notes.txt. A switch to the other branch needs a stash, commit or discard decision. A comparison snapshot includes both edits and app/local.tmp through .worktreeinclude, and skips app/ignored.tmp.

The fixture host confines project requests and custom destinations to directories under `profile/projects` and recognizes linked worktrees it creates in `profile/worktrees`. Git discovery stops before the containing checkout. The helper disables network protocols, prompts and hooks. It checks linked metadata, component redirects and persisted records before worktree operations. These checks protect a trusted fixture from an accidental path or stale record. An executable fixture or a malicious Git project requires an OS sandbox. Ordinary native profiles retain their chosen projects. The installed-CLI verification mode disallows these commands.

The native journeys exercise real Git in fresh profiles, including other-branch reuse, rejected removal of dirty work, id-based cleanup, folder selection and reset, isolated snapshots, conflicting and successful apply, plus stash, commit and discard. The runner does not fetch or push.

## Optional Windows integration checks

From the repository root, choose the checks to run. All four use fresh temporary profiles under `artifacts/gpui` and run only the named upstream host tests.

```powershell
node desktop-gpui/host/tests/desktop-opt-in.mjs --consoles --icons --plugins --login-pages
```

`--consoles` executes synthetic snippets in real Windows consoles. `--icons` contacts the public sites in the icon test. `--plugins` exercises local packages with the installed Claude and Codex executables. `--login-pages` asks the installed CLIs to start sign-in, intercepts the URLs, then cancels. It does not complete a login. The driver discards raw test output and reports a failing Rust source location when available. No account files are copied. The credential store test is outside this runner.

Claude can list built-in tools alongside installed packages even in a new profile. The host keeps installed packages and built-ins separate for mutation checks and serializes them as one list. Entries with `builtIn: true` support Details, Disable and Enable. Uninstall is available only for installed packages. Multiple copies of an ID still require selecting a scope in the CLI.

## Verification record

Windows, 2026-12-18, native host 1655e03 with the temporary-directory adjustment. Formatting and Clippy passed, 1,023 unit tests passed, 82 upstream opt-in tests were ignored and the OS Credential Manager test was filtered as described above. Process journeys passed for profile identity and exclusion, reload, missing providers, unknown commands, whole and staged v3 saves, stale reads, light conversations, drafts, images, sandbox resources, export, sync baseline, workflow files, account mismatch and Codex text streaming with a CLI fixture.

The extended Codex fixture journey also passed on Windows. It covered paged models, usage windows, isolated account discovery, device-code sign-in completion, cancellation of a waiting sign-in, private context metadata, reservation settings, Plan and Fast mode, reasoning levels and Persistent mode. It continued a chat on its parked CLI, released it and resumed the same native thread in a new process. It checked a native fork at the selected turn and manual compaction. Concurrent turns covered duplicate rejection, reload, replay, wrong-account steering refusal, successful steering, interruption, a failed turn, a question, a validated MCP form and a workflow request answered by the window. No website was opened or contacted.

The Claude stream-json journey passed on Windows for account identity, alias resolution, usage, remote code sign-in with a mismatched-state refusal, Plan and Build, stdin prompt attribution and replay, parked model switching, release and native resume, compaction, steering and cancellation. The staged workspace generator and refusal to overwrite it were tested separately.

The Gemini journey passed on Windows using a synthetic agy executable. It exercised the signed-out separation probe and signed-in account, model variants, usage, native ACP launch, advertised loopback MCP server, Plan and Build, continuation on a resumed native session in a fresh process, steering, cancellation and a choice-based ACP elicitation form. All four connections passed discovery in a generated workspace.

The combined Windows verification after the isolation and shutdown changes passed formatting, Clippy, 1,024 unit tests and the process journeys. The 82 opt-in tests and one Windows credential test remain outside the run. Closing a host with a held reply and three queued draft writes cancelled the reply and preserved the last submitted draft. Reopening the profile found no live reply and restored the workspace. Default and explicitly selected Codex fixture launches both checked file-backed login selection.

The raw transport journey submits malformed requests, a staged multiline save with more than 8 MB of UTF-8 text, a queued read and an older byte-array restore in the same process. It checks every byte of the large message after the read and every pre-existing conversation after the restore. The Windows run passed formatting, Clippy, 1,026 unit tests and all synthetic process journeys with the same opt-in and credential test exclusions.

The extended Codex tool journey passed on Windows. It confirmed visualization revisions, kept image, document, table and model reads, image and model comparison groups, valid and invalid byte ranges, HTML artifact events and exact non-overwriting downloads in the disposable profile. It also saved a screen, ran a harmless JSON-printing action both directly and as a kept job, followed its output, listed and forgot it, rejected a missing action and saved and deleted a screen value. These are process and data checks. They do not verify preview screenshots or the GPUI controls.
