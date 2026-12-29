---
paths:
  - "src-tauri/core/src/providers.rs"
  - "src-tauri/core/src/providers/{visualize,questions,sent_files,artifact_tool,workflow_calls,chat_calls,background,codex_chat,after_compaction}.rs"
  - "src-tauri/core/src/{artifacts,console}.rs"
  - "src-tauri/core/src/screens/tools.rs"
  - "src-tauri/core/src/reservations/tools.rs"
---

# What Agent Studio tells its agents

- **The guidance says when to use a tool, in a line; the tool's description says how.** Never repeat one in the other: every request carries both.
- Claude gets a line for each tool its search holds back, Codex for those it holds back itself. Gemini names its tools in the system prompt and keeps the full texts. `time_report` has no line: agents find it by its name.
- The line on questions keeps "never ask for passwords, tokens or other secrets". Those on files begin with "To show the user": without that, agents showed the user pictures they only wanted to look at themselves.
- Claude's tool names stay out of Codex's guidance.
- A session keeps the guidance it began with, which still fits its tools.
- After a change to a text a model reads, ask real models: no mock reads it.
