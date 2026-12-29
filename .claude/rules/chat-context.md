---
paths:
  - "src-tauri/core/src/context_history.rs"
  - "src-tauri/core/src/context_history/**"
  - "native/src/panel/context/**"
  - "native/src/panel/{opened,memory}.rs"
  - "native/src/panel/tests/context.rs"
  - "native/src/usage/panel/context.rs"
  - "native/src/work/known/along.rs"
  - "native/look/holds.css"
  - "native/pictures/mock/holds.mjs"
---

# What a chat's context holds: 2.0's tab Context

The owner's picks: how full it was over time (1B), or as areas (1A), with one reply lit in all of it; what the chat used as pages (2A), or along its replies (2B); each opens as a page where the chat is (3C with the body of 3A); the line it is compacted at can be dragged (4B), and Compact now first shows what stays and what goes (4C).

**It is told by the record the CLI keeps of its session,** so older replies have it too, and nothing more is written with each request.

- Whose record it is, is told by who ran the last reply, never by the account chosen for the next.
- **What belongs to which reply goes by what the record calls it,** and by its order there, never by a clock: over 87 real chats the names said none wrong, the times alone 61. Only what nothing names goes by when it began.
- A record misleads: a line may say when it was queued rather than when it came; a chat gone back in has several ways in one record, of which the last counts; nearly every compaction keeps some messages word for word; a fork has the lines it kept, with their ids. Codex writes a call's result before the count of its request, never counts a request its user stopped, and copies a thread with times of its own.
- **Never guess a size:** what the provider counted is shared out over what came with it. The factors for what nobody counts (0.415 tokens a letter for Claude, 0.288 for Codex, 2,100 a picture) were fitted over real chats.
- After a change run `real_chats_tell_what_they_held` over a copy of real chats (`AGENT_STUDIO_CONTEXT_PROBE` names the app data): it takes each chat back to every one of its replies. Real records hold what no test and no review thought of.
- Follow no link that leads out of the CLI's own `projects`.

**What it says is known.**

- Where there is no record, the sizes the replies saved stand in for it, without the kinds. What was compacted away, and what a reply had that asked nothing since, is not made up.
- What was told of a reply before the chat was compacted goes at once. An answer counts only for the last question about its chat.
- Two skills may have one name (two plugins, a project and its user). Whose a reply used is told by where its file lies, and what is open is remembered by its file.
- What a reply of one chat used is nothing of another's, whose files another computer may have.
- The line is where Claude Code compacts, some 33K short of the size it is given; Codex is given the very number.

**Drawing it.**

- The picture, what was used and an opened page are parts of their own, so that neither scrolling, nor the pointer, nor a reply's words draw the others again. What a part is to show goes into the number it is told apart by.
- A chat may have hundreds of replies: the kinds are one shape each, the marks one strip a page.
- The picture's place is empty and as large as it will be until the first answer.

`node native/pictures/mock/window.mjs <out> holds,holdsmap,holdstracks,holdsbefore,holdsone` pictures it (the other places are under `HOLDS` there), `panel/tests/context.rs` holds a window to it, and `node scripts/native-memory-smoke.mjs` has a real Claude fill one.
