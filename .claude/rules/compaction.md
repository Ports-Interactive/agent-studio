---
paths:
  - "src-tauri/core/src/protocol/{compaction,compact_window,prompt_cache}.rs"
  - "src-tauri/core/src/providers/after_compaction.rs"
  - "src-tauri/core/src/sends/idle.rs"
  - "src/lib/{compaction,idle-compact,auto-compact-defaults}.ts"
  - "src/lib/components/{AutoCompactPicker,AutoCompactSettings,CompactionControls,IdleCompactSettings,CompactingMark,CompactionRow}.svelte"
  - "native/src/work/compaction.rs"
  - "native/src/settings/auto_compact.rs"
  - "native/src/usage/{meter,limits}.rs"
  - "native/src/usage/panel/**"
---

# Compaction and the context meter

- A compaction counts only once the CLI confirms it, also where Claude's result is empty. An unconfirmed one says so. Never say what it saved.
- It is a quiet row among the work, or for `/compact` a row of its own without heading, answer or footer (the owner's words). What a window tells of a chat's last reply is told of the one before it.
- **The size after is the next request's own reading,** never Claude's `postTokens`, which counts the summary alone.
- A Claude summary takes the place of the first message, which carried our guidance and the chat's instructions. So the guidance goes back in through twenty hook answers of 10,000 characters, the most Claude Code keeps of one. Codex keeps its user's messages and needs none.
- **The meter counts to where the CLI compacts,** as its own status line does, never to the model's window. No stream says where, so the running reply asks (`get_context_usage`) at its first requests, after a compaction and when another model answers. Never ask at every request: an answer is some 35 KB. Codex compacts at 90% of its model's window at most.
- The size to compact at is a choice of each chat, and new chats begin with their agent's default from Settings, on every account and device.

**Compacting an idle chat** before its prompt cache ends (off unless set).

- It goes out 54 to 57 minutes after the last request, and never late: one that misses the cache costs more than it saves.
- Only for a chat whose next message would go out with that very cache: its last reply completed or was stopped by its user, with the hour's cache, nothing queued, nothing to undo, an account with room, and not a comparison or a workflow.
- Turns the CLI begins by itself renew the cache as well, so count from the later one.
- It is nobody's message: no alert, dot, count or new time for the chat. It is grey where the chat's own compaction is in the color of work.
- A fork, a conflict copy and a chat whose worktree went have no cache of their own.
