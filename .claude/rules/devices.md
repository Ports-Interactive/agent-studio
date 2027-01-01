---
paths:
  - "src-tauri/core/src/devices.rs"
  - "src-tauri/core/src/devices/**"
  - "src-tauri/core/src/{requests,session}.rs"
  - "src/lib/{app-devices,remote-requests}.test.ts"
  - "tests/{app-devices.spec,app-helper}.ts"
  - "native/src/connections/{devices,computer_dialog}.rs"
  - "native/src/model/accounts.rs"
  - "native/src/viewers/drawings.rs"
---

# Answering the other devices

- The app answers for its computer, window or not, and only to a relay that a sync found to hold its workspace.
- **The heartbeat goes out every 2.5 seconds beside the sync, never behind it:** after 15 silent seconds the relay takes the computer for offline and refuses its work. None of what it says is saved.
- **The relay hands a request over once,** so what was claimed has to be done and answered. Nothing is claimed while the app quits, updates or turns the computer off.
- **Only the computer that was asked says how a request ended.** The relay has requests in memory alone: a start of its own forgets them all, and it is away meanwhile. Never take that, a 404 or a lost network for an end. Whoever does a request tells the relay of it anew (`Request::tells`). Whoever asked waits, and goes by that computer's heartbeats where the relay knows nothing (`devices/routed.rs`, and `routed` in `transport.ts` for the phone: change both together).
- What a request does lives in `requests.rs`, which the window's commands call too. Put a new one there.
- A request names an account or an environment of this computer, never a path to trust. One that was just added elsewhere may still be on its way, so it is looked for during ten seconds.
- The device that asks for a reply publishes the chat first. The app lets a sync bring it, for ten seconds at most, and runs the reply whatever comes.
- A window does for it only what a window can, such as drawing a 3D model.
- The page's own path (`relayTail`, `executeJob`, `retainRunEvent`) stays for an app that says it does not answer devices. Change both together: `node scripts/job-event-cases.mjs` records the page's and `devices/differential_tests.rs` compares them, only when asked.
- **A new request, or a new field of one, reaches another computer only once the VPS runs a release that knows it:** until then the relay refuses it. Say so where a development build is tried with the phone.
