---
paths:
  - "src-tauri/core/src/{shutdown,startup,panics,diagnostics}.rs"
  - "src-tauri/src/{window_recovery,window_health,watchdog,calls,tray,reload_key,main}.rs"
  - "src/lib/{window-answers,window-health,window-behavior,shutdown-watch}.ts"
  - "src/lib/shutdown-watch.svelte.ts"
  - "src/lib/components/{ShutdownCountdown,BackgroundSettings,WindowTitlebar}.svelte"
  - "native/src/{active,watchdog,health,tray,instance,start}.rs"
  - "native/src/watchdog/**"
  - "native/src/sidebar/shutdown.rs"
  - "native/src/settings/background.rs"
  - "docs/promises/desktop.md"
  - "docs/standards/diagnostics.md"
---

# The desktop window, its tray and its recovery

**No command runs on the window's thread.** One that did once left buttons, saves and sends unanswered for an hour. In 1.x every `#[tauri::command]` is async, its body in `panics::caught`, and blocking work starts with `panics::spawn_blocking`. What waits for another program, such as Explorer's taskbar, has a thread of its own.

**A panic ends one reply or one request,** and shows as its error. Anywhere else it ends the app, since what it stopped would be missing without a word.

**A call that arrives twice runs once.** Tauri sends every call in flight again when a WebView2 process restarts, so the page names each (`studio-call`) and the app answers a copy with the first one's answer. After that move raw bytes come as lists of numbers.

**The window comes back by itself** while replies run on (1.x): built again after its browser process ended, after a page was silent for a minute, or drew nothing for a minute while somebody worked at it. Show and move it through Tauri's own calls, never a raw `ShowWindow`, or closing to the tray stops working. Repairs never give up. 2.0 builds its window again when it drew nothing for a minute in use. Ctrl+R and Reload window build it again on purpose, with drafts saved first.

**The tray.** Closing hides the window, and replies, sync and alerts go on (off in Settings). Hiding never ends work or installs an update. Quit does.

**The start.** The guard for app data comes before anything is read: never go around it for the redirected folders a packaged launcher hands on, and never rewrite an installation's identity. A second launch shows the window that runs. From Codex start an already built app with `npm run start:windows`.

**Shut down when chats finish** waits for all this computer would still do by itself, a limit that resets within five hours among it (the owner's rule), and not for servers, Monitors or chats held for their user. A countdown can be called off. A start of the app begins with it off. **Only a debug build writes `shutdown-dry-run.txt` instead: a release build of yours turns the owner's computer off,** whatever its identity.

**Whether somebody is at the computer** 2.0 asks of `active::user_idle()` and never of Windows itself, whose answer the app resets while Keep this computer active is on.

**Diagnostics** never leave the computer (docs/standards/diagnostics.md).
