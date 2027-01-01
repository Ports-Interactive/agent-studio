---
paths:
  - "src-tauri/core/src/providers/{sessions,claude_settings,parked,take_over,defaults}.rs"
  - "src-tauri/core/src/{providers,protocol}.rs"
  - "src-tauri/core/src/{canonical,pool,runner,reply_feed,retention,structured_output}.rs"
  - "src-tauri/src/page_guard.rs"
  - "src/lib/{structured-output,claude-instructions,codex-instructions,claude-options,replies,reply-feed}.ts"
  - "src/lib/components/{ChatInstructions,ClaudeInstructions,CodexInstructions}.svelte"
  - "native/src/chat/{instructions,structured,fallbacks}.rs"
  - "native/src/settings/instructions.rs"
  - "native/src/model/{next,replies}.rs"
  - "docs/promises/sessions.md"
---

# A chat's CLI process, its native session and its settings

docs/promises/sessions.md has what its user counts on, docs/decisions/native-sessions.md and docs/decisions/agents-stay-with-their-chat.md why.

**What a CLI says.** Its lines are translated into the typed events of `protocol.rs`. Never show raw output as HTML, and never emulate a terminal. Prompts go in through stdin: nothing its user wrote ever stands in a shell command.

**The process.**

- A Claude or Codex chat keeps its CLI between replies, and the next reply takes it only when all it was started with still holds (account, computer, folder, executable, launch settings, session). Otherwise a fresh one resumes the session, and what the old one had left running ends: put into that comparison (`pool::fingerprint`) only what a CLI reads as it starts. Never end one for its age: closing a chat is its user's decision. It goes as its user archives or deletes the chat, and as the app quits, but never as a sync brings the archiving: each desktop's start archives its chats and tells the others.
- A CLI ends as a terminal ends it: wait while Claude Code renews its login, close its input, let it exit by itself. Killing it in the middle of a renewal can end the account's sign-in. Stop interrupts in-band, and kills only what does not answer.
- A parked Claude CLI begins turns by itself. Answer what such a turn asks as a reply would refuse it, or it waits for good.
- A reload of the window stops no reply. Its events are numbered, and a window asks for what came after the one it holds. They go in batches: Windows keeps 10,000 messages for a window's thread, and Tauri's channel waits for good for one that failed.
- One reply, or one Undo of files, runs in a chat at a time. Chats run side by side without limit.

**The session.**

- **What is saved as a fingerprint of JSON goes through `canonical.rs`,** never as `json!` writes itself: `serde_json` keeps an object's keys as they come once any crate asks it to, as GPUI does, and 2.0.0 took every chat of 1.x for a stranger's. Run the core's tests both ways.
- A computer, a folder and an agent are fixed once a chat has begun. An account can change, for the next message: accounts that share a directory go on in the same session, any other gets a copy of it, and the old one stays as it is. Find the source by the host's own records alone.
- Refuse a transcript that is damaged or incomplete rather than quietly go on from what the window shows. One that Claude Code's clean-up deleted goes on from the saved messages, and says so. Codex refuses one that is gone.
- Claude Code deletes transcripts after 30 days, whichever session starts first. So every Claude process gets a ten-year period, and so do the computer's own settings where they set none. A period its user set stays.
- A message whose reply could not start goes to the session with the next one.

**What a reply runs with.**

- On a Mac an app opened from the Dock has launchd's PATH, without Homebrew or node: as it starts it takes the one its user's shell says (`src-tauri/core/src/search_path.rs`).
- Chats run with full access and no approval prompts; title and usage queries stay restricted, in runtimes of their own, and inherit none of a chat's settings.
- A choice made while a reply runs is the next one's, and says so. Each reply keeps the settings it ran with.
- **New chats begin with what was last chosen by hand,** and nothing else changes that (the owner's words): not opening a chat, a reply, a retry, or a choice the app made.
- Fast mode is a wish and proves nothing about the service. Structured output that is missing or malformed is a failure and never hidden.
- The guidance never asks an agent to use sub-agents: the owner prefers one agent.
- There is no library of ready-made agents. It was taken out: each chat has its own agent, model, level and instructions.
- Claude's chat instructions have a default, Codex's none. Only a changed text is saved; an empty one turns the default off. Claude's go in as an argument, Codex's as the thread's instructions after the profile's own, and neither into the chat's history.

**The queue** (`queuedMessages`) is synced and merged message by message; what was sent or taken back on either side stays gone. The computer that runs the chat sends the next one, whichever device wrote it. A stopped or failed reply holds them, and their writer gets them back.
