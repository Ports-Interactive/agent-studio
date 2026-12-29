---
paths:
  - "src-tauri/core/src/providers/questions.rs"
  - "src-tauri/core/src/providers/questions/**"
  - "src-tauri/core/src/providers/elicitation*.rs"
  - "src-tauri/core/src/protocol/proposed_plan.rs"
  - "src/lib/{questions,question-drafts,elicitations,plan-implementation,proposed-plans}.ts"
  - "src/lib/components/{QuestionForm,ElicitationForm,PlanApproval,PlanModePicker,ProposedPlan,ImplementPlan}.svelte"
  - "native/src/questions/**"
  - "docs/promises/questions-and-plans.md"
---

# Questions, forms of MCP servers and Plan mode

**An answer belongs to one request.**

- It goes to the very run, connection and request that asked. Refuse one that is stale, foreign, given twice, malformed or withdrawn, and close what waits as its reply stops or its process is gone. A chat read from history has no way to answer.
- Never send a default, open an address or take silence for a yes. Refuse a question that asks for a secret.
- A reply waits for its answer as long as it takes. The user is told once of each question.
- What its reader began to answer is there again when the chat is come back to, in this window's memory only, and is forgotten once sent.
- A question shows as its agent writes it, inert, in the place where it will be.
- Questions and their answers are saved. What an MCP form asks and what is entered there never is: only a receipt, which is never told to a model. That an address was accepted proves nothing about what was done there.

**Several questions** show one at a time, can be gone through in any order, and are sent from the last. Skip is for all of them. In 2.0 they stand in one card, whose last row begins with Decide yourself and ends with Send (the owner's words).

**Plan mode.**

- It counts for the next message and leaves the draft and the choice of agent alone.
- While Claude plans the app refuses its tools for editing, but no command: those only the CLI's own words hold back.
- Leaving it needs its user's yes, with the whole plan before their eyes. Never take a plan, or an old receipt, for that yes.
- A finished plan of Codex that is still the last message offers Implement this plan?, as Codex's own app does, and sends the message that app sends.
- Gemini plans in Antigravity's own mode, asks in its text whether to go on, and gets no question tool.

**What Claude Code still asks with permissions bypassed,** such as `rm` on `$D/*.png`, nobody answers in a chat. The owner wants this as Claude's desktop app has it: refuse with the words Claude Code uses there, its reason included, with no Allow button and nothing allowed by itself. Speak of planning only while the CLI says it is in plan mode. docs/decisions/a-dangerous-removal-stays-refused.md has why.
