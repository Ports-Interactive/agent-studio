---
paths:
  - "src-tauri/core/src/{cut_off,powershell,restart,computer}.rs"
  - "src-tauri/core/src/{powershell,restart}/**"
  - "src-tauri/core/src/sends/after_stop.rs"
  - "src-tauri/core/src/server/restarted.rs"
  - "src-tauri/core/src/reservations/notices.rs"
  - "native/src/stops/**"
  - "native/src/model/{cut_off,computer}.rs"
  - "src/lib/{cut-off,after-stop,after-stop.test,started-chats}.ts"
  - "tests/after-stop-viewer.spec.ts"
---

# What stops the chats from outside

docs/BACKGROUND.md, After a restart, and docs/DIAGNOSTICS.md, PowerShell does not start, have the whole of it.

**A chat a stop cut off waits for its user** (the owner's pick 1E: a card with Continue, and "All 5"). Nothing goes on by itself, which was drawn too and turned down: twice the same stop came again soon after the chats went on, and once one of them had caused it.

- The reply is marked with what stopped it and when (`cutOff`). Whoever ends the app says so before the first reply is cancelled (`cut_off::stopping`), and a start marks what nothing could mark. Keep its error `INTERRUPTED`: workflows, merges and earlier releases go by it.
- A stop the user asked for is no news to them, on the phone neither.
- What the computer that ran a reply says of its end stands over what any other device knows, but for one that saw it complete.
- There is one way to go on, `after_stop::go_on` on the computer that runs the chat, asked by a window or a phone: only that computer can tell whether the chat still goes. Whoever asks names the reply and the settings their user saw.
- Anything new that sends by itself asks `cut_off::waits` first, and says of such a chat neither that it finished nor that it is idle.
- What the reply had asked stays pending, and its answer goes along as the chat goes on. A plan to approve does not: only the reply that asked could act on it.

**A PowerShell that does not start** is found by looking and never by a time limit: a loaded computer takes minutes for a start that goes well.

- Only one of the app's own that stands still tells it, since a chat's may just sleep. Look once more right before anything is ended.
- The command waits until its user stops it (the owner's pick 2B: a card below it with Restart… and Stop the command).
- Go by the reply that ran it, never by the chat, whose next reply would inherit the card.
- Ask Windows nothing while `known` is held, which the gate, the heartbeat and the restart read. Look at nothing and start nothing while a chat measures.

**Restart…** (the owner's pick 3C) has each chat save where it stands and end its reply before the computer restarts.

- Everything goes by the reply, never by the chat, and each step names the restart it means, since a press may come late.
- A chat is ready once its file says so, never because its reply is gone: a full disk would lose what the app says it saved.
- Never add a step that no chat can pass. Whoever cannot be told or saved offers "Don't wait" for that chat.
- Cancel counts at every moment it can be pressed, and has go on, once, each chat whose reply was ended for the restart.
- By itself it restarts only as the core finds every chat ready at that moment, and no more once anything went wrong.
- Only the released app restarts a computer, and only through `restart::now`, never by calling `shutdown::restart`. Any other build writes `restart-dry-run.txt`.

These rules stand two and three times, in the core, in the page and in 2.0's window (`native/src/model/cut_off.rs`): `same_stops` and `sameStops`; `cut_off_with`, `waitsAfterStop` and `waits`; `times`, `stopsInARow` and `in_a_row`. Change them together. `node scripts/native-stops-smoke.mjs` tries all of it in a real window, up to a dry restart.
