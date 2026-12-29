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
  - "native/src/model/device.rs"
---

# What this device keeps of its interface

- On the desktop it lies in app data (`device-settings.json`), so that a fresh WebView2 profile loses nothing; in a browser in local storage. The page goes through `deviceStorage()` and never through `localStorage`.
- It is this device's alone: never in the workspace, exports or sync. The look holds only what differs from the default.
- The page gets it before its own scripts run, so the theme is there from the first frame. A reload takes along what the app had yet to save.
- Changes go one at a time and in order. A file that cannot be read is never written over.
- A new setting's name goes into `copiedKeys` too, by which the first page of an older installation copies over what WebView2 held.
- What only the next page of the same run reads may stay in WebView2's storage.
