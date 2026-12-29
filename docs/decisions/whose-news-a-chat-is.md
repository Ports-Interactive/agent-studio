# What works for a chat or a workflow is that one's news

Holds since December 2026.

**What was decided.** A chat that a run started belongs to the run, and one that an agent started works for its chat. Neither tells the user how it
ended, and neither counts. Only a question of theirs reaches the user. The list shows them under the row they work for, and only while they work. The
rest is listed in the chat itself, for good. Two chats of a workflow stay the user's to write in: the one that makes a static one, and the one a
dynamic one was started in.

**Why.** The owner, step by step:

- 1 December: "all chats from the workflow should be kept under the workflow and not show as a normal chat". The badge had counted every chat that a
  workflow had started.
- 3 December, of the review of pull requests that starts by itself: "I'm also getting this notification constantly where I ideally shouldn't". So a
  run that a trigger started tells of a question and a failure, never of its end.
- 20 December: agents should start chats themselves, "without needing to use a entire workflow for this", and they "would show as subchats by default
  (associated)".
- 24 December: under a row "only … the currently running chats rather than everything", with "a way to see the history of all related workflows, chats
  and sub-agents".
- 24 December: "sub-chats spawned by a parent chat shouldn't notify neither count as pending chat".
- 26 December: "Can you stop showing the spawned subchats cards at the bottom of the agent reply (on the finished)?"

**What was there before.**

- **A step could keep its chat among the user's** ("Show in your chats"). It went on 1 December: every chat of a workflow stays with it, also one that
  a step keeps over many runs.
- **Everything ever started under its row,** with what is in History folded away. 1.x still has that.
- **One count for a chat and those it started,** also once one of them had ended. 1.x still has that too.

**What follows.** Whoever starts something has to hear how it ended, since the user does not: an agent waits for it, or is woken once a chat it
started has ended (a workflow it started wakes nobody, so it is told to wait), and a run hears it from its step. A chat that a deleted run leaves
behind is the user's again, or nobody would ever see it.
