---
paths:
  - "src-tauri/core/src/resources.rs"
  - "src-tauri/core/src/resources/**"
  - "src/lib/resource-usage.ts"
  - "src/lib/resource-watch.svelte.ts"
  - "src/lib/components/{ResourceTracker,ResourcesDialog}.svelte"
  - "native/src/resources/**"
  - "native/src/model/resources.rs"
  - "native/src/sidebar/foot.rs"
  - "docs/promises/reservations.md"
---

# The CPU, memory and GPU meters

- Each meter shows the whole computer's use, with Agent Studio's part (its agents and their commands) over it in the accent. 2.0's Compact draws the whole alone, against the owner's wish. A press opens who uses what. Off reads nothing.
- Compact is the default, Full a row of its own, and in 2.0 also on the same row as the buttons, all of them the owner's picks. Short of room the percentages go first, then the names, of all three at once, and the buttons never.
- They have their room before the first reading, so that nothing moves.
- Read only while the window can be seen, one ask at a time. A window in the tray tells its page that it is visible, so ask `window_recovery::shown`.
- A GPU's use is its busiest engine's. A process's memory there is its local usage, since the dedicated one counts what it shares.
- Readings stay in memory: never saved, synced or exported. Desktop only. macOS reads nothing yet, and Linux no GPU.
