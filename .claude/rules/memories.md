---
paths:
  - "src-tauri/core/src/memories.rs"
  - "src-tauri/core/src/memories/**"
  - "native/src/work/known.rs"
  - "native/src/work/known/**"
  - "native/src/panel/{memory,opened}.rs"
  - "native/src/panel/tests/context.rs"
  - "native/src/chat/story/after.rs"
  - "native/pictures/mock/knew.mjs"
  - "scripts/native-memory-smoke.mjs"
  - "src/lib/memory-use.ts"
---

# The skills and memories of a reply (2.0)

The owner's picks: a second line under a reply names the skills it used and the memories it wrote, and counts those it only opened (1B). What the chat used stands in the tab Context (2C, `chat-context.md`). What the model was given anyway stands apart (3B). 1.x and the phone keep their Memories card.

**What counts.**

- Tell it from the calls and edits a reply records, so that older replies tell it too. `agent_studio_core::memories::is_memory` alone says which files are memories, `memoryFile` in `file-changes.ts` for the page.
- A search, a wildcard and a command that failed are no reads. A folder's `MEMORY.md` is a list and counts for none, since Claude's model has it from the start; Codex looks its own up, which counts. A memory both read and written counts once, as written.
- One file has many names: accounts that share their projects each name it by a path of their own (`key_of`), those of an account that keeps to itself are its own (`root_of`). Read its text from the environment of the account that ran that reply.
- **What a command wrote** leaves no edit, so the memories a command names are read as it begins and again as it ends (`memories/watch.rs`). Never credit it with one it does not name: other chats write memories of the same project all the time. What nobody can tell is not told.
- What was given comes from Claude Code's answer to `get_context_usage` and its `InstructionsLoaded` hook, and from Codex's `instructionSources`. The hook is answered at once and decides nothing. What it says for a sub-agent is not the chat's.
- What was given stays until the context is compacted, so a reply was given what its session began with and all that came since the last compaction. Another agent begins with its own.

**The record** (`Message::memory`) is work of its reply, as its calls are: chats held light leave it out and give it back, and the relay puts it back into what an app that does not know it uploads.

**Editing and forgetting** goes through one call, `manage_memories`, on the chat's own computer.

- Only files of a memory folder are ever written or deleted, and a link that leads out of it is not one.
- A change goes over the version its writer saw and no other, since an agent may be writing the same file: look again right before the change, take a file aside before it is deleted, and bring none back over another.
- Forget asks first, and takes the memory off the folder's list. Undo brings back both, and leaves alone what somebody else wrote there since.

The line under a reply is known before it is drawn: one that came later would move the chat. A long chat's commands are read away from the window's thread, once for every copy of a call.
