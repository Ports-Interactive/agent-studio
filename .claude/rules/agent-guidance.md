---
paths:
  - "src-tauri/core/src/providers.rs"
  - "src-tauri/core/src/providers/{visualize,questions,sent_files,artifact_tool,workflow_calls,codex_chat,after_compaction}.rs"
  - "src-tauri/core/src/{artifacts,console}.rs"
  - "src-tauri/core/src/screens/tools.rs"
  - "src-tauri/core/src/reservations/tools.rs"
  - "docs/CAPABILITIES.md"
---

# Agent guidance

- Agent Studio's guidance, which a chat agent reads in its first message (Codex), in its system prompt and again after a compaction (Claude) or in Antigravity's system prompt (Gemini), says when to use each of Agent Studio's tools in a line, and leaves how to the tool's description (requested 2026-12-17: "Reduce Agent Studio's injected instructions, removing duplication and loading specialized guidance when relevant"; `capability_sections` in `src-tauri/core/src/providers.rs`), which every request carries for a loaded tool and an agent reads as it looks a deferred one up. Never repeat a tool's description in the guidance: Claude gets a line for each of visualize, send_files, compare_files and studio_ask_user (`POINTER`, `COMPARE_POINTER`), since Claude Code's tool search holds them back, the one for studio_ask_user keeping "never ask for passwords, tokens or other secrets"; a Codex chat gets none for the tools it keeps loaded and a line for compare_files, which it holds back; the paragraphs on screens, on reserving the computer and landing, on starting chats (`chat_calls::GUIDANCE`) and on workflows are short and point to their tools' descriptions, which keep every detail (`RESERVE_DESCRIPTION` and `LAND_DESCRIPTION` the whole procedure of a measurement and of a landing); and show_artifact's description says how to make a page (`artifacts::page_guidance`), the guidance only when, while Claude's fallback fence keeps the viewer's limits in short (`PAGE_LIMITS`). Claude's names of the tools (`Claude: mcp__agent_studio__…`) stay out of a Codex chat's guidance (`without_claude_names`), and an empty section leaves no gap. Gemini, whose system prompt names the tools of Agent Studio's MCP server, keeps their full texts (`gemini_system_prompt`), and so does a fenced page's guidance (`PAGE_RULES`). A new chat's guidance went from 12,696 to 3,230 characters in Codex and from about 12,970 to 5,509 in Claude, and the tools a Codex request keeps loaded from about 18,000 to 8,649 characters (`HELD_BACK`, docs/NATIVE-SESSIONS.md). Sessions begun before keep the guidance they started with, which still matches their tools, so nothing tells them of the change. See docs/CAPABILITIES.md.
