# Rust migration: the Rust base

Today the window does more than show the app. It also syncs chats, records replies, sends messages and runs workflows, so the server has to keep a hidden one open.

These tickets move that work to Rust. At the end, the window is only the interface, the server runs without one, and an interface of any kind can be put on the Rust core: the page of 1.x, or the native window planned for 2.0.

Do them in order. After each one, the app works as it did before.

## 1. Free the Rust core from Tauri

The Rust side reaches Tauri in 324 places in 42 files, through `AppHandle`. Put what it needs (telling an interface what changed, the app's folders, alerts, the windows it opens) behind an interface of its own, which Tauri implements now, and the server and other windows later.

**Done when:** the core builds and runs its tests without Tauri.

**Done** (2026-12-19): the core is `src-tauri/core` (`agent-studio-core`), with no Tauri among its dependencies. What it asks of the window goes through `App` and `Interface` (`src-tauri/core/src/app.rs`); the window's crate keeps the commands until ticket 11.

## 2. Let Rust own the chats

The window loads, changes and saves the chats today. Make Rust the only one that does, with the window showing them and asking for changes.

**Done when:** the window never saves a chat itself.

**Done** (2026-12-19): the app is the only one that writes the chats (`src-tauri/core/src/chats.rs`). The window asks for changes (`change_workspace`): of a chat the app took a change of from this window, what changed since (its other fields, the order of its messages, the messages that changed or came), and otherwise the chat whole. The app applies each change to the chat as it saved it, so a message the window did not name stays as the app has it, and saves; a test fails if the page calls a save command, and `save_workspace` stays for the native smoke scripts. What a change holds is still worked out in the page (replies, sync, sends), until tickets 3 to 5 move it.

## 3. Sync in Rust

Rust keeps this computer's chats and the sync server's the same, and merges the changes when two devices edited the same chat. A mistake here could delete chats everywhere, so test it on a copy of real chats first.

**Done when:** chats sync without the window.

**Done** (2026-12-20): the app syncs this computer's chats with the relay itself (`src-tauri/core/src/relay_sync.rs`), and polls by itself while no window does. A poll reads what moved on either side since the checkpoint, merges it by the rules of `src/lib/sync.ts` ported to Rust, sends what changed here and saves what changed there. The port was compared with those rules on the 450 merges the window's tests make and on 30,499 built from a copy of 1,653 real chats (`scripts/sync-merge-cases.mjs`, `src/lib/sync-cases.test.ts`), and two windowless apps sync through the relay in its tests. A chat the relay holds that this version cannot read, by the schemas the window reads chats with (`relay_sync/shared.schema.json`, exported from zod), is neither taken in nor deleted. The window's poll asks the app to sync, then sends its heartbeat and takes its jobs (ticket 6 moves those); it takes in what the sync saved between its own saves, and a change it built on a copy the sync replaced is merged by the app. The Viewer, and a desktop whose app does not say it syncs (`app_syncs_chats`, which the browser tests' mocks do not know) or whose relay has no per-conversation revisions, keep the window's TypeScript sync.

## 4. Record replies in Rust

What an agent writes and does goes straight into the chat, instead of passing through the window.

**Done when:** a reply is saved in full without the window.

**Done** (2026-12-20): the app records each reply it runs in its chat itself (`src-tauri/core/src/reply_record.rs`). Every event that goes to a window goes first into the reply's message as the app holds it, by the rules of `applyRunEvent` in `src/lib/activity.ts` ported to Rust, and the app saves the message into its chat at the pace the window saved it, its end before the window hears of it. So does what background work reports after its reply ended, and the app adds to its chat a turn its parked CLI began by itself. The window shows each event and saves none of it; a copy of a recorded reply it sends, as after the end, is merged with the app's. Each part of an event is taken as the window's schemas parse it, and the refinements they check beyond JSON Schema are followed by hand, with a test that fails when they change (`refinements.txt`). The port was compared with the window's rules on the 8,564 events its unit tests apply (`scripts/reply-record-cases.mjs`) and on a real Claude reply, and a QA build saved a real reply in full while its window held no page (`scripts/reply-record-native-smoke.mjs`). An app that does not say it records replies (`app_records_replies`, which the browser tests' mocks do not know) leaves recording to the window.

## 5. Send messages from Rust

Rust starts every reply: the messages you send, the queued ones, and chats that continue after a usage limit.

**Done when:** a queued message is sent without the window.

**Done** (2026-12-20): the app starts every reply this computer runs (`src-tauri/core/src/sends.rs`). The window asks it to send a message (`send_message`) and follows the reply: the app adds the message and its running reply to the chat as it is saved, in one save, makes the run request from that chat and starts the CLI. By itself, with or without a window, it sends a chat's queued messages as each reply ends or only waits for background work, goes on with a chat once the usage limit that stopped it resets, compacts idle chats before their prompt cache expires, and starts the next run of a comparison that runs one at a time (`src-tauri/core/src/sends/watch.rs`); the window did those two as well, so they moved with the rest. As the app starts, it waits up to a minute for a window to say which chats its workflows drive, which it leaves to them. The history a request carries, the plan after a limit, the queue's steps and the idle compaction are the window's rules ported to Rust, compared with them on the 317 cases its unit tests make (`scripts/send-cases.mjs`) and on 1,940 requests built from a copy of real chats (`src/lib/send-cases.test.ts`), and a real Claude answered a queued message with no window and in a QA build whose window held no page (`scripts/app-sends-native-smoke.mjs`). The window still asks for a new chat's title and folder icon, and takes the messages other devices send through the relay (ticket 6). The Viewer, a chat on another computer's account, and an app that does not say it sends (`app_sends_messages`, which the browser tests' mocks do not know) keep the window's own path.

## 6. Answer other devices from Rust

Rust tells the other devices that this computer is online, and does what they ask: run a chat, list folders, sign in to an account.

**Done when:** a chat started on the phone runs without the window.

**Done** (2026-12-20): the app itself tells the relay that this computer is online, and does what the other devices ask of it (`src-tauri/core/src/devices.rs`). Its heartbeat goes out every 2.5 seconds beside the sync, with each account as it was last found, the replies it runs and the chats its Monitors keep at work, and it takes all the requests the window took: replies, titles, models, usage, folders, git repositories, screens, plugins, kept results, steering, Undo and sign-ins among them. A reply another device asks for is the app's as any other: it runs the request, records the reply in the chat that device published, and goes on with the chat's queue after it, while a window that is open shows it. Where no window does, the app connects to its relay by itself a minute after it starts, and checks the accounts, since a device sends only to an account whose computer says it is signed in. The events a request carries follow the window's rules ported to Rust (`retainRunEvent`), compared with them on 50,201 events (`scripts/job-event-cases.mjs`), and a real Claude answered a chat started on a phone with no window, and in a QA build whose window held no page and then ran no script (`scripts/app-devices-native-smoke.mjs`). Still a window's: the workflows and the chats agents started (ticket 7), registering this computer and the accounts found on it, the titles and folder icons of chats started here, ending the replies the app's last stop interrupted, and drawing the views of a 3D model, which needs WebGL. An app that does not say it answers devices (`app_answers_devices`, which the browser tests' mocks do not know), or a relay without per-conversation revisions, leaves all of it to the window.

## 7. Run workflows from Rust

Rust runs both kinds of workflow, including their schedules and triggers.

**Done when:** a scheduled workflow runs from start to end without the window.

**Done** (2026-12-20): the app runs this computer's workflows itself (`src-tauri/core/src/workflows/`). It chooses their store, the relay's once its revision answer names one and this computer's own until then, moving its workflows up; claims, drives and hands over the runs under their leases; fires their schedules and triggers, Watch triggers included, and builds the runs a webhook leaves pending; answers the workflow and dynamic workflow tools of the replies it runs, `workflow_status` waits included; and follows the chats agents start for their starters (`src-tauri/core/src/started_chats.rs`): their tools, their waits, the starters it wakes and the chats the heartbeat says wait for them. The engine of both kinds is the window's ported to Rust, synchronous, each run advanced on a thread of its own. Its rules and its runs were compared with the window's on 450 workflows made at random and the window's own unit tests, about 9,600 looks at a run and 7,000 tool calls (`scripts/workflow-cases.mjs`, `workflows/differential_tests.rs`): every rule alike, and the runs alike but for two where the window, writing over a conflict, left an agent running that it had stopped. A run's agent on another computer's account goes there as a relay request (`devices/routed.rs`). The window reads and writes the store through the app (`workflow_store`) and shows what it tells (`studio-workflows`): it keeps the views, the edits, the answers to a run's questions and the alerts. The app ran a scheduled workflow from start to end with no window in its tests, on this computer's store and on a relay's, and in a QA build whose page ran no script, with a real Claude (`scripts/app-workflows-native-smoke.mjs`). Still a window's: ending the replies the app's last stop interrupted, which the app waits a minute for before it ends those of its runs' chats itself. The Viewer, and an app that does not say it runs workflows (`app_runs_workflows`, which the browser tests' mocks do not know), keep the window's TypeScript path.

## 8. Start the server without a window

In server mode, the app no longer opens a window, so it needs neither the webview nor the virtual screen.

**Done when:** the server does everything it does today with no webview running.

**Done** (2026-12-20): a server opens no window (`src-tauri/core/src/server/`). `server::serve` runs the app's core alone, with no interface, so it needs neither a webview nor a display: the desktop app runs it in server mode in place of its window, and `agent-studio-server` (`src-tauri/server`) is the same program built without Tauri, on the desktop app's data folder. What the window still did for a server is the app's: before anything runs it registers its computer in the registry, ends as interrupted the replies its last stop cut short, gives up titles still being chosen and gives a folder to a chat that names none, then lets go of what deleted chats held; it connects to its relay at once and says its start is saved, so nothing waits a minute for a window; it finds its CLIs and accounts as it starts and every five minutes while it runs nothing, adding a CLI's own login as the window did; and it ends a reply nothing runs and no request names. Stopped by its service it ends as a window's close does, a second server on its data folder refuses to start, and one whose runtime takes no work for five minutes ends for its service to start it again. Those are the window's rules ported to Rust, compared with them on 9,000 cases made at random (`src/lib/server-start-cases.test.ts`, `server/differential_tests.rs`), and a real Claude answered a chat a phone started on both programs, started as the VPS's service starts them, with no webview at any time (`scripts/server-native-smoke.mjs`). Not a server's: drawing the views of a 3D model, which needs WebGL (views kept from an earlier drawing still go), and the WSL distributions of a Windows server, which only its window found. The VPS still runs the AppImage under `xvfb-run` and `dbus-run-session`, which go unused until ticket 9.

## 9. Switch the VPS over

The VPS installs the version without a webview, and what only the webview needed is removed.

**Done when:** there is no webview on the VPS.

**Done** (2026-12-20) in the repository, and on the VPS from the first release that carries the server, once its updater is reinstalled from this change (`scripts/vps/install.sh`): each release publishes the server built without a webview for Linux, `Agent-Studio-Server_<version>_amd64`, which the release workflow's Linux build builds and signs with the updater key for its version, and the VPS runs it as its host (`scripts/vps/update.ts`). The updater authenticates it as it does the installer, installs it root's and read-only under `/opt/agent-studio/server/<version>`, asks it in the sandbox whether it runs as a server, and runs it from a unit with neither `xvfb-run` nor `dbus-run-session`; for the host it installs only sudo and curl. A host an earlier updater ran from the AppImage is begun again from the release's server, runs on as it is until a release has one, and once the server stays up the AppImages under `/opt/agent-studio/host` go with their link. The packages installed for the webview stay, since the updater removes no package and Xvfb also serves another service there. The program links only libc, libm and libgcc_s, the updater accepts the signature the Tauri CLI makes of it as the workflow makes it, and `scripts/vps/smoke.mjs` ran every scenario of the updater on the VPS with a Linux build of it: its first release took the place of an AppImage host run under Xvfb, ran with no display or session bus, paired with the relay as a server and listed a folder for another device. With it the VPS no longer draws a 3D model's views, which only a window draws (ticket 8).

## 10. Settings out of the page

The desktop page keeps settings in WebView2's own storage, which nothing but the page can read: the theme and appearance, panel and sidebar widths, the installation's id, usage readings, workflow preferences and the other `agent-studio.*` keys. Move them into app data, read and written through Rust, and copy each over once.

**Done when:** a fresh WebView2 profile loses nothing.

**Done** (2026-12-20): the app keeps this device's settings in app data (`src-tauri/core/src/device_settings.rs`, `device-settings.json`): the theme, the appearance and the looks `app.html` opens in, the widths of the sidebar and the panels, the accounts' last usage readings and the kinds of limit their bars showed, the instruction warnings dismissed, the agent workflows start with, the workflow alerts already shown, the 3D models' lighting and the folder browser's hidden files, each by the name the page gave it, as its text. The installation's id was already the app's. The window hands them to its page in a script that runs before the page's own (`src-tauri/src/page_settings.rs`), so the theme still shows before the app has loaded; the main window is built in `setup` for that, and one built again after WebView2 failed is handed them as they are then. The page reads them from memory and asks the app to keep each change (`change_device_settings`, `src/lib/device-storage.ts`), and a reload takes what it held from the session's storage. The first page that finds nothing kept copies over what WebView2 held, once, which the app takes only while it keeps nothing; WebView2's copies stay, for an earlier release. Left there, since only the next page of the same run reads them: a stall's record, written while the app does not answer, what a starter has yet to hear and the artifacts the window opened. A test fails on any other use of the browser's storage and on a setting the copy would miss, and a QA build lost nothing with its WebView2 profile deleted (`scripts/device-settings-native-smoke.mjs`): it copied an earlier release's settings over once, showed them with the profile deleted, and showed the latest choice after a reload, in a window built again and from app data changed while it was closed. The Viewer, and an app that hands its page nothing (the browser tests' mocks), keep them in the page's storage.

## 11. One interface API

Everything an interface does goes through one Rust API: commands in, a stream of what changed out, chats read one at a time and never the whole workspace. The page's 122 commands become calls of it, and it can serve two interfaces at once.

**Done when:** the page uses nothing else, and a test drives a chat from start to end through it without a window.

**Done** (2026-12-21): everything an interface does goes through the app's one interface API (`src-tauri/core/src/api.rs`). An interface connects, and from then on hears the stream of what the app tells, as every interface that listens does; it makes calls, a name and its arguments in and JSON or bytes out, with what a call reports as it goes, as a reply it follows, told to a sink of its own; a call that acts runs once however often it arrives, and its panic is its error. The page's 118 calls of the app are calls of it under the same names: the window hands each to it as the page sent it (`src-tauri/src/forward.rs`) and keeps a command of its own only for what only a window has, 19 of them (`src-tauri/src/surface.json`: its tray, taskbar badge, health and repair, claude.ai panes, looks, app updates, and the two calls the native smoke scripts read and set up a workspace with). Chats are read by id, a list at a time, each alone from its own file, and no call answers the whole workspace: a file of an earlier version still comes whole, once, for the page to bring up to date, and the page's fallbacks to whole reads went. It serves any number of interfaces at once: each follows the replies it asks for, so two follow one reply and a reload of one leaves the other's, and each that holds the chats keeps a view of its own, so what one changes reaches the others as what the sync saves does, and their changes merge by the sync's rules rather than one writing over the other. A test drives a chat from start to end through it with no window while a second interface hears each change, follows the same reply and has its own change merged (`api/tests.rs`); `src/lib/interface-api.test.ts` fails on a call or event of the page that neither side declares; and a QA build's page went through it alone: 119 calls, 49 of the API's, none but the API's, its window's and Tauri's own (`scripts/interface-api-native-smoke.mjs`).

## Not changing

The interfaces look and behave as they do, and so does the sync server: these tickets only move work out of the page. The desktop's native window is planned on the `2.0` branch, in `docs/MIGRATION-2.0.md`.
