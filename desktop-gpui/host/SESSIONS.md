# Session ownership

A saved session and a running process have different lifetimes. Reusing a process still requires the 1.x fingerprint, a healthy CLI, the same native session and the same chat. The host also requires the original connection, instruction source and borrowed login to remain valid.

## Account changes

The worker compares the fields affecting account ownership when replacing the saved fleet. A running profile receives its permission under that same lock. A lookup using stale account data cannot claim new permission. This uses only the cached fleet. It never reads conversation files or session transcripts to test a parked process.

Changing the account, provider, computer, login mode, shared context, distribution, Windows lender or local terminal permission retires the associated profiles. A change followed by a quick undo still expires the old processes. Label, color and discovery updates leave the current session available.

A foreground reply keeps its input and output until settlement. Afterward its process can return to the idle pool only while authorized. An expired process cannot adopt a spontaneous turn or replace a newer process for the same chat. The cleanup task passes each expired idle child through normal provider shutdown outside the registry lock. Quitting awaits the outstanding shutdowns. An unexpired background monitor remains active without an idle timeout.

No on-disk session schema changes are required for process retirement. A fresh process can still resume a valid, unchanged conversation through the original provider-specific session code.

## Sign-in and extension jobs

A sign-in ticket or MCP authorization awaiting the browser keeps the same grant as its profile. Invalidating its connection makes that ticket ineligible immediately and schedules only its own child for shutdown. Transient changes to another account cannot dismiss a valid sign-in. The fixture runs both waiting protocols together with a non-routable test URL. The test withdraws the two permissions separately, verifies process closure and rejects codes and callbacks against obsolete tickets.

## Checks

Run `node host/verify.mjs` from `desktop-gpui`. The isolation suite exercises concurrent account replacement, stale launch snapshots, process reattachment, late returns, profile dependencies, terminal permission changes and two commands saved in succession. Its staged Codex CLI logs process IDs and input closure only inside the disposable fixture. It verifies a reconnect retains the native thread, the unaffected account keeps its process and an active turn can still be steered after the change. This is synthetic verification. It does not establish live provider or physical device behavior.
