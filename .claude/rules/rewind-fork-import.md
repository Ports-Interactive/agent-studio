---
paths:
  - "src/lib/{rewind,forks,imports,undone-edits}.ts"
  - "src-tauri/core/src/relay_sync/undone.rs"
  - "src-tauri/core/src/{undo,imports}.rs"
  - "src-tauri/core/src/imports/**"
  - "src-tauri/core/src/providers/sessions.rs"
  - "src/lib/components/{RewindDialog,UndoFilesDialog,ImportChats}.svelte"
  - "native/src/history/**"
---

# Rewind, undo of edits, fork and import

docs/promises/sessions.md has what its user counts on, docs/decisions/rewind-and-fork-from-a-copy.md why. Try a change with a real CLI: `installed_claude_rewinds_and_forks_keep_their_native_context`, and the same of Codex.

**Rewind** goes back at once, without a question, puts the message back into the composer ahead of any draft, and can be undone until the next message.

- The next reply goes on from a fork of the native session that ends where the last kept reply ended, with its tool results and compactions and nothing of what was discarded. Where no session holds that reply, it begins anew from the saved messages and says so: a rewind never fails a reply.
- A Codex fork never goes to another account: its record would carry what was discarded.
- What was discarded never comes back through an older checkpoint.

**Undo edits** takes back only what the edit tools recorded on this computer, never what a command did.

- Windows name files by what a preview told, never by a path of their own. Every chosen file is compared whole first, then all of them change or none.
- What was undone is told in `undoneEdits`, and for earlier releases in `filesUndone`: read it through `allUndone`, `anyUndone` and `isUndone`. A mark can go away again. `undone-edits.ts` and `relay_sync/undone.rs` change together.
- It keeps the native session, whose next context says once that files were restored.

**Fork** copies the saved history with ids of its own. The source, its session, queue and draft stay as they are, and nothing is sent. Its first reply goes on from a fork of the source's session. A Standalone fork gets a folder of its own.

**Import** lists chats of the CLIs on this computer and in its WSL, by keys of the host's and never by a path or session id a window names.

- The original is never changed: the first reply forks it.
- Read only the desktop app's index of chats: the folders around it hold its settings and sign-in.
- A chat runs where its folder is. Compare a distribution's name without case (`wsl::same_distribution`), and never rewrite the saved one, by which sessions are bound. One chat that is in WSL and as a copy here is listed once.
