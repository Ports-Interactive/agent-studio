---
paths:
  - "src/lib/{subagents,side-panels}.ts"
  - "src/lib/components/{SubagentPanel,RunningSubagents,PanelResize}.svelte"
  - "native/src/panel/{mod,page,crew,file}.rs"
  - "native/src/panel/crew/**"
  - "native/src/panels/**"
---

# Sub-agents and side panels

**Side panels belong to their chat.**

- One stays open while something else shows, and is there again as its reader left it: scrolled, on its tab, with its source. That is this window's memory: never saved, synced or exported.
- What opens, closes or changes its width beside a chat leaves the line being read where it is.
- A panel beside the chat that is shown again, or that a reply opened, takes no keyboard focus. A drawer over the chat does, as any dialog.
- A rewind leaves what is open as it is. A card or a version the chat has had before is no news, so nothing loads again or opens for it.
- In 2.0 there is one side panel of two widths (the owner's words): one for what a reply made (an artifact, a visual, a file; `At::is_made`), one for its tabs. Each edge changes its own. Never size what opens by what was open before it.
- What a reply opens by itself takes the place of the tabs, and of what opened by itself before, and opens a panel its reader had closed. Only what they opened themselves stays, while the panel is open.

**Sub-agents.**

- Its panel, in 2.0 a page in its chat's place (`sub-agent-pages.md`), shows its task, then its messages among its own calls in their order, and its result, all of it whole.
- 2.0's panel stands beside whatever page has no workflow's graph around it, which `workflows::made_at` tells, and not whose chat it is. Of a chat that a workflow's run started it offers nothing that changes that (`Of::is_users`).
- Its model and effort are what its CLI reported, never the chat's settings. Claude Code tells the effort only to the hooks of its calls.
- Its messages, reasoning, plan and usage stay out of the parent's answer. A late sign never brings one that ended back to life.
- One that is resumed goes on in its own row, also by a later reply, under the call that started it. Claude Code names it by `agent_id`.
- The result of one that a sub-agent started is what its parent read, without the frame around it, and never the file a placeholder names.
