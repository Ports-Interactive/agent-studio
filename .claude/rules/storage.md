---
paths:
  - "src-tauri/core/src/{chat_files,chat_additions,chats,workspace_file,saved,parts,light,light_chats,memory,reply_record}.rs"
  - "src-tauri/core/src/{reply_record,chat_additions}/**"
  - "src/lib/{saved-parts,chat-changes,kept-work,detached,domain}.ts"
  - "relay/saved-state.ts"
  - "scripts/vps/state-file.ts"
  - "native/src/model/{workspace,chat}.rs"
  - "native/src/model/workspace/**"
  - "native/src/settings/workspace_data.rs"
---

# What is saved, and how

**The user's chats survive whatever happens.**

- Each chat is a file of its own, and `workspace.json` lists them. A save writes the chats first, then replaces the list in one step, then lets old files go: keep that order, on the relay too. On the computer a changed chat gets a new file, never the old one written over, and only what its running reply adds goes to the end of a file beside it, in `chat-additions/` ([why](../../docs/decisions/a-file-for-each-chat.md)). On the relay it keeps its name and is replaced in one step, since the updater copies the folder while the relay saves.
- **Read a chat through `chat_files::Store` alone,** and tell its saves apart by `Entry::name`: its own file stays the same while a reply adds to it. Nothing added says how a reply stands, and none is left as the app ends: 1.x up to 1.5.11 reads the chat's own file alone.
- **A missing list or file is never "no chats".** Chats without their list refuse to open, and nothing is saved or synced meanwhile: an empty list once written over them made the sync delete every chat on every device.
- Only the app changes saved chats. A window asks for changes, by what differs from the copy it had, and a message it did not name stays as the app holds it. Never save less of what a rewind took out than is saved.
- A window may hold chats without their work ("light"). Read a chat whole before recording work in it, and never take a light message for one without work.
- Replace a list only through `chat_files::replace`: a plain replace fails on Windows while something reads the file.
- Never edit in place a chat the relay holds: it saves those that are another object than the last one.
- `light-chats/` is only a cache. Nothing waits for it, and nothing else reads it.
- What an older version wrote stays readable, and a version refuses a file it is too old for, without changing it.
- Credentials never go into exports or tests.

**The app records its replies itself** (`reply_record.rs`), by the rules of the page's `applyRunEvent` ported one by one: change both together. `node scripts/reply-record-cases.mjs` records the page's and `reply_record/differential_tests.rs` compares them, only when asked. A schema's zod refinements are followed by hand and listed in `refinements.txt`.

**In the page.**

- Whole reads never go through its `$state` proxies: a page's JavaScript ends at 4 GB, and proxies took 2 of them. Read through `detached.ts`.
- Svelte keeps the value a state object was made with for as long as that lives, so work that comes inside a chat can never be let go again: let a chat in light, and give it its work by assignment.
- No saved file crosses between page and app as one text: a text holds 512 MB at most.

**Memory.** An allocation Windows refuses waits up to a minute before Rust ends the app (`memory.rs`). Keep it, and stream what is large.

`state-file.ts` imports nothing of the project: the VPS's updater has only its few files. It also reads the relay's chats, and of a host `installation.json`, `workspace.json` and `chats/` (`hostReplies` in `scripts/vps/update.ts`): where one of these changes its form, that has to read both.
