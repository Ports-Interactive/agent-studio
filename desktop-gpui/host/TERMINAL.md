# Terminal logins

A normal desktop starts with Studio-managed accounts. To use an existing terminal account, choose **Connections → Add account → Use this computer’s terminal login** on the owning desktop. The CLI may use paid credits. Grant account changes or plugin, skill and MCP changes separately. To revoke access, edit that connection and clear the terminal option, or disconnect it. Changing the label or color preserves the existing permissions.

The application delegates authentication to the installed CLI. The CLI continues to manage its own login, configuration and history. Agent Studio does not import credentials or treat this grant as permission to copy the terminal profile. Importing history is a separate action.

## Scope

* One terminal login per provider on its owning desktop. Codex and Claude support local desktop accounts. Antigravity requires Windows. A Windows desktop can also approve the independent [Linux distribution](LINUX.md) login for Claude or Codex. No terminal grants are issued through the PWA, a command sent over sync, the isolated installed-provider verification mode, or an unattended service.
* `terminalLogin: true` on a saved isolated connection with `sharedContext: "none"` requests a terminal login. It conveys no permission. The owning desktop uses the private native client’s `terminal_permissions` and `set_terminal_permissions` methods after saving the matching connection. Access requires a local approval with matching connection, account, provider and environment. Changing its identity or disconnecting it prunes that approval.
* The private file `terminal-logins.json` holds identifiers and permissions only. It stays out of workspace backups, shared metadata and sync. Invalid entries, duplicate identities and unavailable local permissions fail closed. The host verifies the connection before issuing a child process. Typed command checks also cover requests originating on other devices.
* The selected CLI sees its normal home. The host, shared context sources, history staging and managed sessions stay on their private paths. CLI-managed behavior such as token refresh and recording new sessions remains subject to the CLI. The two extra checkboxes govern explicit account and extension management operations within Agent Studio. They do not sandbox agent commands.
* QA uses a marked synthetic profile, fake CLI binaries and a dedicated `terminal-test-home`. It never resolves the user’s normal home. Do not substitute an installed CLI in this mode.

## Verification

From `desktop-gpui`, run `node host/verify.mjs` for the isolated host, including synthetic terminal profiles for all three providers. After building the debug desktop run `node qa/workspace-native.mjs --debug --terminal-login --native-only` for the Windows journey with the fake Codex app-server. Repeat with `--narrow` for the small window. The separate `--fleet` browser journey checks that a paired Viewer cannot grant access. These checks do not establish live provider authentication.
