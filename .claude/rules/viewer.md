---
paths:
  - "src/lib/{browser-store,browser-workspace,light-chats}.ts"
  - "src/service-worker.ts"
  - "relay/{server,web,downloads,sessions}.ts"
  - "src/lib/components/{WorkspaceLogin,InstallOptions,BrowserStatus}.svelte"
  - "docs/promises/sync-and-phone.md"
---

# Agent Studio Viewer, the page on the phone

- **It controls and never executes:** every reply, folder, model and usage question goes to the computer that has it. It is no computer of the workspace and claims no work.
- It opens on sign-in, and shows nothing of a workspace before the server confirmed the session. Signing out, an ended session and another workspace clear what it had.
- Cache only the app's public shell, never an answer of the relay. Nothing written offline is replayed.
- Its copy lives in IndexedDB, a chat an entry, with an index that also names what it changed and has not published. A reload goes on from that, so nothing it only received ever counts as its own change (the owner: "the mobile is just a viewer, how can it have a conflict?").
- **It holds chats light,** without the work their replies recorded and without the source of pages: iOS closes a page at 2.9 GB and above. It reads a chat whole to show, fork or export it. The relay puts the work back into what a light copy uploads.
- A reload stops no reply.
- A session outlives updates and restarts of the relay. Only digests of session ids are stored, and a new pairing key ends them all.
- The relay's connection is one thing, whether a computer is online another. An offline computer keeps its choices, and is asked for nothing.
- A quiet, healthy connection shows no banner.
- Everything works by finger, in the safe areas and above the keyboard. A swipe opens the drawer only in a phone's width, with one finger, and leaves sideways scrolling and dialogs their own. No non-passive listener waits between swipes.
- Installers come only from the relay's fixed list. Build the page before its tests (`npm run build`).
