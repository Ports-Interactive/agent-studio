# Session ownership

A saved session and a running process have different lifetimes. Reusing a process still requires the 1.x fingerprint, a healthy CLI, the same native session and the same chat. The host also requires the original connection, instruction source and borrowed login to remain valid.

## Account changes

The worker compares the fields affecting account ownership when replacing the saved fleet. A running profile receives its permission under that same lock. A lookup using stale account data cannot claim new permission. This uses only the cached fleet. It never reads conversation files or session transcripts to test a parked process.

Changing the account, provider, computer, login mode, shared context, distribution, Windows lender or local terminal permission retires the associated profiles. A change followed by a quick undo still expires the old processes. Label, color and discovery updates leave the current session available.

A foreground reply keeps its input and output until settlement. Afterward its process can return to the idle pool only while authorized. An expired process cannot adopt a spontaneous turn or replace a newer process for the same chat. The cleanup task passes each expired idle child through normal provider shutdown outside the registry lock. Quitting awaits the outstanding shutdowns. An unexpired background monitor remains active without an idle timeout.

No on-disk session schema changes are required for process retirement. A fresh process can still resume a valid, unchanged conversation through the original provider-specific session code.

## Sign-in and extension jobs

A sign-in ticket or MCP authorization awaiting the browser keeps the same grant as its profile. Invalidating its connection makes that ticket ineligible immediately and schedules only its own child for shutdown. Transient changes to another account cannot dismiss a valid sign-in. The fixture runs both waiting protocols together with a non-routable test URL. The test withdraws the two permissions separately, verifies process closure and rejects codes and callbacks against obsolete tickets.

A Viewer can save a new account before its computer has reported it. A heartbeat in that interval may contain no status for the new ID. After saving, the sign-in action rechecks the exact connection and its owner. It discards only a missing entry from a still-online computer that supports sign-in and has that provider installed. It never replaces an explicit report or requests a terminal login.

## New conversations

Choosing **Chat** in Connections remembers the selected provider and account on that device. Opening an existing chat leaves those defaults alone. The `/new` command keeps its current execution target, starts with the device's model and reasoning settings and leaves the old chat's private instructions and output schema behind. An account selected by automatic balancing never replaces a named preference. A screen that starts a chat cannot set a device default.

Disconnecting a profile retires its default for blank chats, local usage readings and remembered limit bars. Existing drafts retain their original profile and remain unsendable until the user selects an available account. Reconnecting a matching name on this or another computer does not authorize a draft to move. A failed save leaves the original account in place for Retry.

## Checks

Run `node host/verify.mjs` from `desktop-gpui`. The isolation suite exercises concurrent account replacement, stale launch snapshots, process reattachment, late returns, profile dependencies, terminal permission changes and two commands saved in succession. Its staged Codex CLI logs process IDs and input closure only inside the disposable fixture. It verifies a reconnect retains the native thread, the unaffected account keeps its process and an active turn can still be steered after the change. This is synthetic verification. It does not establish live provider or physical device behavior.

After a debug desktop build and `node web/build.mjs`, run `node qa/workspace-native.mjs --debug --fleet`. It uses a private Windows desktop, an offline second computer in the fixture and paired Chromium and WebKit. The Viewer tests delay only the disposable IndexedDB write acknowledgement while two heartbeat responses arrive. The account must persist on the original host and its synthetic sign-in must complete there.

Run `node qa/workspace-native.mjs --debug --accounts` to exercise explicit starts across agents, account changes during a reply, synthetic sign-in and disconnection. Run the same driver with `--balance` to check automatic selection and excluded accounts, and `--usage` to inspect account meters in the picker and reopen a saved Viewer draft.

Run `node qa/workspace-native.mjs --debug --native-only --terminal-login --disconnected-drafts` to inject a failed disconnect, retry the save, then remove the account and check its drafts and meters across restart. Add `--narrow` for the compact window.

## Transfer between a terminal login and a managed account

A saved terminal login authorizes the selected CLI to use its own authentication. It does not authorize reading personal history. A terminal profile has a distinct opaque local binding in the existing session record. Resuming this account uses its own provider session without inspecting the disjoint Studio shadow profile. The CLI still controls direct native resumes, including same-account Codex forks. Managed-only profile transfers retain the 1.x path.

When a switch would copy a transcript across the terminal boundary, only the local desktop can decide.

- **Allow once** authorizes the displayed source, destination, provider and active reply. A Codex fork can require verified prefixes of its paginated ancestors. A Claude fork uses a temporary validated copy. An incomplete record, a mismatched identity, a duplicate, a conflicting destination, a path escape or a link aborts the transfer. Existing files are never replaced.
- **Use saved messages** creates a new native session and reports the discontinuity in chat. Tool details and compacted context do not travel. If the user revoked the terminal login or removed the source, only this option and cancellation remain. This step requires an account switch in the request and the desktop owner's explicit choice, including for automatic account selection.
- **Cancel** ends that attempt without sending a prompt to the destination. Stopping the reply or losing the helper retires its dialog. Revoking a permission invalidates all corresponding outstanding choices, even across an immediate reapproval.

The desktop checks the selected connection and active reply again on click. The worker verifies the saved chat, provider, connection, history revision and run before reading any selected transcript or replaying messages. A different account, stale run or missing record fails closed. Independent requests queue behind a visible modal. Native transfer tickets do not enter the ordinary event stream, a paired device, the workspace or a relay command. The paired device sees only a generic waiting status.

The selected terminal home is the same one given to the CLI. For WSL the existing path query addresses the selected distribution's own login directory. The host accepts only this distribution's share, plain files with a single link, the approved home and, for separate Linux accounts, the existing ownership marker. The personal directory cannot be an alias for Studio's namespace. If ownership cannot be established, choose **Use saved messages** on a fresh attempt.

### First reply after an import

An approved terminal connection can receive an imported chat. It is excluded from the ordinary source catalog. Even a populated Studio shadow directory must not let a paired device request the CLI's personal thread list. To import terminal history on the desktop, open **Import chats** and select **Read terminal and Claude Desktop history**. This authorization ends with the dialog.

Codex forks by thread ID. When a first reply would put an imported rollout into a terminal profile, the owner chooses on that computer. The source is the named Studio account or **Imported chat · Studio** for a private copy. If a retained snapshot is gone, the desktop offers only cancellation or an explicit fresh session from saved messages. The host never substitutes the current contents of the original terminal home. An approved new copy uses the verified lineage and checks existing IDs before staging. Later replies on that account resume in its CLI.

### A missing Claude terminal session

A delegated login can resume its own native chat without granting access to the terminal's projects. When Claude Code explicitly refuses the requested session ID before any output, the original binding stays intact. **Retry** lets the desktop owner choose **Use saved messages** or **Cancel**. A fresh session carries earlier messages as context, with just the current request sent as human input. A successful start replaces the local binding when the CLI reports its new session ID.

An exact match is required for the session, input, account, folder and active desktop permission. The offer is single use and in memory. A restart, changed input or revoked login discards it. Any partial answer, different session, tool activity or ambiguous refusal follows the ordinary provider error path. Nothing retries or replays on its own.

### Antigravity sessions

A successful ACP resume may omit its session ID. Explicit rejection of the requested session as missing retains the 1.x recovery path. A login request, quota limit, transient or unknown error, mismatched ID or malformed reply leaves the prior binding in place and sends no prompt. Retrying after the problem clears can still resume that binding.

Antigravity keeps its own conversation files. An explicit account change starts a new native session and shows the saved-message notice. Switching back continues from the latest saved messages. Neither operation reads a private transcript.

### Verification

The isolated host journey runs both directions with synthetic Codex rollouts. It checks truncated files, conflicting contents, a second rollout for the same ID under another date, hard links, prefix boundaries, revocation, selecting a different account during approval, duplicate answers, a foreign command port, cancellation, restoring a grant and declining the copy. It also verifies that an empty private Claude shadow does not trigger a reset, that a selected Claude transcript is read from the correct test home, and that a genuinely missing managed transcript still triggers the normal replay.

The Windows terminal journey also sends synthetic ACP refusals, malformed results, a successful resume with no ID, an explicit missing session and a round trip through another Gemini account. It checks the binding file and the exact session, prompt and profile recorded by each CLI.

The import journey plants a shadow sessions directory and checks that an ordinary listing starts no terminal process. It also uses the host's managed and device import paths, confirms the selected CLI's exact fork ID and rollout on disk, moves the source and tests a missing retained copy.

Run `node qa/workspace-native.mjs --debug --terminal-login --transfer --native-only` from `desktop-gpui` after building the debug application and isolated fixture. Add `--missing` for the missing Claude session journey. It simulates a refusal over stderr and a structured error, verifies that cancel retains the original binding and checks the context-only frame after confirmation. Add `--narrow` for the narrow layout. Both runs operate on a fresh marked QA profile. The Linux path checks use synthetic path strings and isolated ownership files, without opening a distribution. A real WSL distribution and provider account remain separate checks. No sign-in, terminal history or settings from an installed system are part of these tests.

Add `--revoked-draft` to save a draft on a terminal account, revoke its permissions and reopen Studio. The draft keeps the original connection and cannot send until a new grant. On Windows, add `--draft-contention` with that flag to hold the old draft open across a save, check that the previous file remains intact and verify the Retry action after the reader closes. The test uses only the synthetic QA profile.
