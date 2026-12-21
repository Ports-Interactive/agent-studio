---
paths:
  - "src/lib/device-storage.ts"
  - "src/app.html"
  - "src-tauri/core/src/device_settings.rs"
  - "src-tauri/src/page_settings.rs"
  - "src/lib/{appearance.svelte,model-lighting.svelte,workflow-client.svelte}.ts"
  - "src/lib/{usage-cache,shown-limits,instruction-size,workflow-preferences}.ts"
  - "src/lib/components/{SidebarResize,PanelResize,FolderBrowser}.svelte"
  - "scripts/device-settings-native-smoke.mjs"
---

# This device's settings

- What this device alone keeps of its interface lives in app data on the desktop (requested 2026-12-20: "Work on the ticket 10 of the RUST-MIGRATION.md", whose test is that a fresh WebView2 profile loses nothing): the theme and appearance, the sidebar's and panels' widths, the accounts' last usage readings and the kinds of limit their bars showed, the instruction warnings dismissed, the agent workflows start with, the workflow alerts already shown, the 3D models' lighting and whether the folder browser shows hidden files. The page reads and writes them through `deviceStorage()` (`src/lib/device-storage.ts`), never `localStorage`: `src/lib/device-storage.test.ts` fails on any other use of the browser's storage than those it lists, each with its reason, and on a setting name the copy (`copiedKeys`) lacks.
- The app keeps them in `device-settings.json` (`src-tauri/core/src/device_settings.rs`), each by the name the page gives it, as its text, and hands them to the window's page in an initialization script that runs before the page's own, in the top frame and on the app's own origins only (`src-tauri/src/page_settings.rs`, `__AGENT_STUDIO_SETTINGS__`). The main window is built in `setup` for that, from its config with `create` turned off, and a window built again after WebView2 failed carries them as they are then. A reload of the page takes what it held from the session's storage (`agent-studio.device-settings`) with the changes the app had yet to answer, which it sends again; the script in `app.html` reads the same, so the theme shows before the app has loaded.
- The page sends each change a moment after it is made, one call at a time and in order (`change_device_settings`), and again after a failure, later each time. The app never writes over a file it could not read, and a file it cannot understand counts as nothing kept.
- The first page that finds nothing kept copies over, once, what an earlier release kept in WebView2's local storage (`copiedKeys`, sent as `copied`), which the app takes only while it keeps nothing; WebView2's copies stay as they were, for an earlier release. A browser, the Viewer and an app that hands nothing over, as the browser tests' mocks, keep them in local storage as before.
- Left in WebView2's storage, since only the next page of the same run reads them and a fresh profile is made only as the app starts: a stall's record (`agent-studio.window-stall`, written while the app does not answer), what a starter has yet to hear (`agent-studio.unheard-chats`) and the artifacts the window opened (`agent-studio.opened-artifacts`). The Viewer keeps all of its own there.
