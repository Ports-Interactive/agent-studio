# Import from this computer

A new **Import chats** dialog reads the separate Studio profile. Only an explicit local selection can request the computer's terminal and Claude Desktop history. There is no saved preference and no equivalent action in the viewer, unattended service or installed-CLI verification mode.

## Contract

Use `Client::device_history_available` to decide whether to show the option. On a worker, `Client::device_history()` returns a `DeviceHistory` and a source listing for this installation. Pass each source ID to `DeviceHistory::list`. The result goes through the same `studio_revisions::Listing` and catalog as the private profile. Only a job from that catalog can go to `DeviceHistory::import(job.args())`. Convert and save the result exactly as in the private flow. Dropping the handle retires its opaque selection keys. A connection loss also invalidates them.

The host refuses this capability over ordinary commands, including pre-serialized requests. The helper verifies its mode, installation, unchanged fleet, provider, source, selected account and current file identity. The production client derives roots only after activation from the desktop user's home, the CLI home overrides and the usual Claude Desktop metadata locations. A marked test host accepts only its own `fixture-history` tree. No selection accepts a caller-supplied filename, account profile path or distribution.

## Reads and retention

- Claude enumeration checks UUID-named project transcripts and Claude Desktop's per-organization Code session indexes. The existing CLI status query matches connected Studio accounts to the recorded organization. A Desktop chat with no match remains readable without assigning a different organization's connection.
- Codex keeps both active and archived rollouts. When an archived chat is selected, only its new private copy appears under `sessions/` so the reader and the native fork can resolve it. The original stays under `archived_sessions/`. A transfer to a terminal account checks both destination trees and refuses a conflicting or duplicate ID.
- Codex enumeration reads rollout summaries and optional session titles. Ambiguous duplicate rollout identities are excluded. The selected chat uses the existing paginated app-server reader with an empty temporary CLI home containing only the selected transcript and any recorded prefixes required by its fork lineage.
- The local roots exclude relative paths, drive roots, network drives on Windows and traversals. Links, reparse points and multiply linked files are rejected. Folder checks reject external shares and accept only known WSL distributions managed on this computer. Imported history never authorizes opening arbitrary attachment references. Inline images are retained and unavailable references are counted.
- Only validated selected transcripts are kept under the Studio profile's `imports/device` directory. A private record binds the random subdirectory to the conversation, source computer and provider. Subsequent native forks use that local copy. The original store may move or disappear. No CLI login, profile database, configuration or complete history directory is transferred.

## Verification

Run `node qa/workspace-native.mjs --debug --terminal-login --transfer --archived-transfer --native-only --narrow` on a Windows debug build to exercise the archived import in the native app. The driver verifies the approved terminal fork ID, active copy, untouched archived source and empty private shadow.

Run `node host/verify.mjs` from `desktop-gpui`. The isolated reader tests cover traversal, links, duplicate identities, stale files, account boundaries and bounded-by-record Codex ancestry. The host journey exercises an empty device, multiple organizations, unknown ownership, wrong dialogs, changed connections, partial writes, a reply over 16 MiB, two-page Codex conversion, attachment isolation and a fresh host forking the imported Claude and Codex sessions after both source transcripts are moved. The UI journey uses this same large fixture. CLI processes are synthetic protocol fixtures. Real user stores, installed CLIs and live credentials are outside this test.
