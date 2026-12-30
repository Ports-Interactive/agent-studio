---
paths:
  - "native/src/chat/whose.rs"
  - "native/src/composer/talk.rs"
  - "native/src/composer/tests/talk.rs"
  - "native/src/shell_tests/whose.rs"
  - "native/src/work/within.rs"
  - "native/src/work/within/**"
  - "native/src/sidebar/rows/under.rs"
  - "src-tauri/core/src/background_work/{tells,notes}.rs"
  - "src-tauri/core/src/providers/about.rs"
  - "scripts/native-sub-agents-smoke.mjs"
---

# A sub-agent's page in 2.0

In 2.0's window a sub-agent opens as a chat in its chat's place (the owner: "show the sub-agent like a real chat rather than opening it on the right panel … but have a clear indicator that it's a subagent not a sub-chat"). 1.x and the phone keep its panel.

**It is its chat's.**

- Its conversation is made of what its chat's replies record of it and of nothing else (`work/within.rs`), so whatever shows a chat shows this too. Never write a second way to draw it. A later reply that wakes it has another record under the same call: that is one conversation, and what acts on it names it by `agentId`, its CLI's own id.
- Where the chat is meant, as for the side panel, its limits or its row, ask `Place::of_chat`, never `Nav::chat`.
- Nothing on the page reads that chat as it is drawn, or it would be drawn with every word of the chat's reply: ask `chat::shown_of` and `chat::face`.

**Told apart everywhere** by the line under the head and a small sign on the print: a robot and the accent for a sub-agent, a grey speech bubble for a chat an agent started. The sign never takes the place of a row's one icon.

**What its user writes there** goes to the sub-agent itself while that works in Claude Code, and otherwise to the agent of its chat, which alone can wake one, or reach one of Codex's.

- To the sub-agent by Claude Code's hooks (`background_work/tells.rs`): with the result of its next call, or in place of its end. Claude Code has a request of its own for this and refuses it to all but Claude's own app: never pass for that app.
- To the agent of its chat as a message `about` the sub-agent (`providers/about.rs`). It may never reach that agent as if it were meant for it: what cannot say whom it is about is refused. `about` never goes into a steer's receipt, for which earlier releases refuse the whole chat.
- Nothing of it is ever lost. The box lets go of words once the app has saved them, and what comes back is in the box and saved there before the app is asked to let go of it: twice is better than nowhere. After a change here have the answers come in every order, and get lost (`composer/tests/talk.rs`). Each review found another order that cost words.

**The agent that started it hears of it too,** or it takes what its sub-agent did otherwise for a mistake, whatever the report says.

- In a call it hears by that call's hook. In none it is told by a message that begins no turn (`background_work/notes.rs`), whose lines are kept from everybody by what sees each line of the process first (`Watch::observe`): the CLI may take it after the reply, or as the next one begins.
- Never ask Claude Code for the hook of a turn's beginning (`UserPromptSubmit`), for this or anything: where nobody answers it in time, the message that began the turn is thrown away.

**Checks.** `node scripts/native-sub-agents-smoke.mjs` has a real Claude start one that is written to, woken and stopped. After a change to the hooks or to what an agent is told, also read what the agents of `installed_claude_sub_agents_read_what_their_user_writes` say of their sub-agents, which no test can judge.
