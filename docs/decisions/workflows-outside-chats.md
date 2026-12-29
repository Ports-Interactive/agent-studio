# A workflow lives outside any chat

Holds since October 2026.

**What was decided.** A run is a document of its own, in a store beside the chats: on the relay where it has one, else on this computer. One
computer's app works on it at a time, under a lease that it renews, and another takes over once that lapses. Its agents are ordinary chats, on any
computer and any account.

**Why.** On 16 October 2026 the owner asked for work that goes across chats, agents, accounts and computers. Such work takes days, and no computer is
on for days.

**What was nearer, and what spoke against it.**

- **Claude Code's own workflows** run inside one chat: one session, one computer, one account, as long as that reply lasts. They stay as they are,
  beside these. For that reason there is no slash command here: `/workflows` is Claude Code's.
- **The workspace, where the chats are.** A run changes every few seconds and its history grows for days, and the workspace goes to every device as
  one document. So the store has a revision for each document, and a history that is only added to.
- **The window doing the work.** 1.x's did until December 2026. A window that stood still took its workflows down with it, so the app does it now,
  with or without a window.

**What follows.**

- What a step or an agent waits for is never a failure.
- An orchestrator's chat is only a session. What has to last goes into the run: the plan, the notes, the questions.
- The computer that works, the user who answers and an agent who edits write at once. So two writes are merged, each question, note, step and agent by
  itself, and neither goes over the other.
- Two computers that see one event have to come to the same run, so its id is worked out from the event, and a deleted id is never taken again.
- A command in a workflow is run as it is written. It gets what a run read as variables alone, since that comes from pull requests, web calls and
  other people.
- Saved runs and the code still call a dynamic workflow a mission. The interface says static and dynamic: the owner asked for that on 19 October 2026.
