---
paths:
  - "src-tauri/core/src/{api,app}.rs"
  - "src-tauri/core/src/api/**"
  - "src-tauri/src/{forward,interface,lib}.rs"
  - "src-tauri/src/surface.json"
  - "src/lib/{transport,window-answers}.ts"
  - "src/lib/interface-api.test.ts"
  - "scripts/interface-api-native-smoke.mjs"
  - "native/src/{client,desktop}.rs"
---

# The app's one interface API

The core does what the app does. Windows, the phone and the server only show it and ask it (`src-tauri/core/src/api.rs`).

- **Never add Tauri to the core.** What it asks of the interface it runs in goes through `App` and `Interface`. Its states live in `App::state`: a Tauri lookup of a core state compiles and panics.
- A new call goes into its area's module there, its work into the module that does it, or into `requests.rs` where another device can ask for it too. Never put one into a window's crate, but for what only a window has.
- A call that acts runs once for each name it comes with. Its blocking work starts with `panics::spawn_blocking`.
- `api/surface.json` lists every call and event, and tests hold it. `UPDATE_API_SURFACE=1` writes it anew.
- **No call answers the whole workspace:** chats are read by id, in lists.
- Several interfaces may be open at once, each with a view of its own. What one changes is told to the others, and two edits of one chat at once keep both.
- A view moves on only once its change is saved, or the change is lost with the next try.
- The page reaches the app only through `transport.ts` and `window-answers.ts`. A page whose app gives no answer fails to load, rather than taking that for no chats.
