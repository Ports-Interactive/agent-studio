---
paths:
  - "src-tauri/core/src/providers/gemini_*.rs"
  - "src-tauri/core/src/protocol/acp.rs"
  - "src-tauri/core/src/protocol/activity/acp.rs"
---

# Gemini chats

They talk to Antigravity over its Agent Client Protocol, with an `agy acp` process for each reply, which nothing parks. Titles and folder icons stay in print mode. Usage is asked with `agy usage --json`, never `--print`.

- A chat resumes its session and sends only what that lacks. Antigravity ignores a new system prompt on a resume. A rewind, a fork or a refused resume starts a new session from the saved messages and says so.
- Answer every request of the agent, or its turn waits for good.
- The answer is the text after its last tool call, or the last text before it where the turn ends on a call. Bodies of files are never recorded.
- Our tools reach it through an MCP server on 127.0.0.1 with a token of its own for each reply, and in WSL through this program as a relay, since WSL's loopback is another. Accept only calls that name the reply's own session.
- **Never name a Gemini model by yourself:** an account's plan may not have it, and the reply is refused. New chats, titles and icons use the CLI's own default, and the picker offers what `agy models` lists.
- Its protocol has no Fast mode and no structured output.
