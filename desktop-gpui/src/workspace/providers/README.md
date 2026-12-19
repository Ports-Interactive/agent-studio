# Connections and managed WSL profiles

Sources include `FleetManager.svelte`, `+page.svelte`, `cli_queries.rs`, `wsl.rs` and `lending.rs`. The local and remote cards use the same GPUI component and store. Only the owning desktop inspects executables, registers distributions and installs Claude Code or Codex in WSL. Opening Connections never installs a CLI.

A refresh checks the host accounts immediately, then applies ownership changes from the host before its distributions. Each asynchronous reply must still match the captured connection, environment and scan. A failed installation remains retryable. A discovered Windows login is saved before dependent WSL profiles are created. Removed distribution connections stay removed on refresh and restart. The original native provider services handle locations, WSL execution, process ownership and sign-in. No access token enters the GPUI state.

## Isolated verification

Run these from `desktop-gpui` after building the debug desktop and browser payload. The driver uses a new private profile with synthetic CLIs on a hidden Windows desktop. A staged WSL substitute parses a known command, reports UTF-16LE distribution names and responds to installation requests with local fixture markers. No installer script runs.

```powershell
node qa/workspace-native.mjs --debug --inventory --native-only
node qa/workspace-native.mjs --debug --inventory
```

The native journey checks running and stopped distributions, a failed inspection, a rejected Windows shim, install refusal and retry, two borrowed accounts, disconnect, refresh and restart. The second command also pairs the desktop with the local 1.x relay and verifies the narrow viewer in Chromium and WebKit. It checks management and the absence of remote install and managed Add actions. QA profiles deliberately refuse WSL login, folder and execution requests. These checks do not establish actual WSL process behavior, paid provider authentication, network installation or physical-device support.

## CLI updates

The native Settings card follows `CliUpdates.svelte` and `cli-updates.ts`. The worker emits `studio-cli-update` snapshots. Each completed update invalidates only that provider’s model lists on that computer. The next check reads the installation again. Older replies cannot replace a newer status event.

```powershell
node qa/workspace-native.mjs --debug --cli-updates
```

This test writes settings only inside its new disposable profile. The normal check and settings commands publish scripted installation outcomes behind the host fixture guard. The driver verifies all three switches, the Claude policy notice, a failed check, a successful retry, matching model refreshes, duplicate snapshots and restart. It never runs an installer or contacts a release channel. See `host/README.md` for package eligibility.
