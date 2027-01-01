# Sessions

What whoever uses the app can count on in what an agent keeps of a chat: from reply to reply, on another account, after a rewind, a fork, an import or
a compaction, and while it works on by itself. A change that breaks a line here is a fault, unless the owner asked for it. **1.x**, **2.0**, **the
phone** and **the desktop** (both windows) say where a line holds; without one it holds in all three.

## A chat goes on where it was

- **The next reply knows all of the ones before it,** also what the agent only read, ran or thought and never wrote into the chat: after days, after a
  restart of the app and after one of the computer, in 1.x or 2.0, whichever answered last.
- **An agent stays with its chat between two replies,** however long that waits and however many chats there are. What it left running, such as a
  server or a watch on a pull request, goes on. Claude and Codex.
- That ends only as the user archives or deletes the chat, quits the app, rewinds or undoes edits; after a reply that failed, but for one that a usage
  limit stopped; as an agent that measures stops what chats at rest left running; or with the next message where the agent has to start anew: on
  another account, with another reasoning level, another Codex model, Plan instead of Build, Fast turned on or off for Claude, another size to compact
  at, other instructions for every chat, or after an update of its CLI.
- **No reply is ended for how long it takes.** Its agent ends it, its user, a limit of the provider, or a failure that is named.
- Stop leaves the chat able to go on with all it knows, and with Claude and Codex a server running that the agent had started for its user. Only a CLI
  that does not answer for five seconds is ended with all it started.
- A window that is reloaded or built anew stops no reply and leaves out nothing of it. **The desktop.**
- A reply that nothing runs any more does not stay on Responding for good. While the app is connected to its relay it ends it by itself within half a
  minute, and alerts nobody; without one the next start does, and in **2.0** Stop at once.
- One reply runs in a chat at a time, and chats run side by side without limit.
- A message whose reply could not start is not lost to the agent: it reads it with the next one.
- Retry goes on from where the attempt broke off. The agent is asked to look at what is done before it does anything again.

**Where it cannot go on, it says so.**

- A session that Claude Code or Antigravity no longer has is replaced by a new one made from the saved messages, and the reply says that earlier
  details are gone. A Codex chat whose session is gone refuses the message; a fork of it goes on from the saved messages.
- A copy that a conflict of the sync made goes on from the saved messages, and its first reply says so. The other of the two keeps the session.
- A session that is damaged, or belongs to another computer or folder, is refused and left as it is. The app never goes on with less without a word.
- **Claude Code deletes sessions after 30 days, but not those of the app's chats.** For that the app writes a period of ten years into the settings
  that Claude's terminal and app share, only where they name none. A period that its user set stays.
- Sessions stay on the computer that ran them, in no sync, no export and not on the relay. Deleting a chat leaves the CLI's own record of it.

## Another account

- **A chat can go to another account of the same agent at any time,** also while a reply runs. The change counts from the next message, and the window
  says so. The running reply ends on its own account, where steers, answers and Stop still reach it.
- The chat takes all its agent knows along: results, reasoning, what was compacted. What still ran in the background ends with the first reply there.
- Going back to the first account goes on from the newest state, never from where that account had left off.
- No login goes along, and the first account's own session stays as it is.
- A Gemini chat goes on there from the saved messages, and says so.
- With Claude and Codex the account it comes from must still be connected. Without it the message is refused, and the chat stays as it is.
- The agent, the computer and the folder stay once a chat has begun. **2.0** can move one to a worktree of its folder, and it takes all it knows along
  ([Worktrees](worktrees.md)).

## Rewind

- **Rewind here goes back to before a message at once,** without a question; `/rewind` asks which. The message returns to the message box with its
  pictures, ahead of what was written there.
- **Undo brings everything back,** replies, pictures and work, until the next message is sent: after a restart too, and from another device. In the
  window that rewound it also takes the message out of the box again, unless it was changed.
- **Files stay as they are,** and the app says so. The agent hears it with its next message.
- The agent forgets what was taken out and keeps all before it, also back across a compaction.
- Where that cannot be done (an imported reply, a very old one, Gemini, Codex on another account) it goes on from the saved messages and says so. A
  rewind never makes a reply fail.
- It needs a chat at rest: no reply that runs and no message that waits to be sent.
- What was taken out never comes back by itself from another device.

## Undo edits

- It takes back what the agent's own edits did to the files in a reply. **What a command did is not undone,** and the dialog says so.
- **A file that was changed since is never written over.** Each is compared with how the reply left it before the first one changes.
- **2.0:** all the files change or none, and an Undo that a crash cut short is finished before the next. In **1.x** one that breaks off says that some
  files may be as before already, and pressing it again does the rest.
- **2.0:** files can be chosen one by one, those of all replies of the chat can go together, and what was undone comes back by a press right after it.
  In **1.x** and on **the phone** it is all files of one reply, or a refusal where one has changed.
- The copies it needs stay on the computer that ran the reply, in no sync and no export. Another device asks that computer, which has to be on.
- It is not there for private files, links, files outside the chat's folder and files that are no text. One such file takes it from the whole reply,
  whose work says why.
- The reply keeps what it had changed, marked as undone. The agent goes on with all it knows and hears of it once.

## Fork

- **Fork makes a chat of its own,** from the whole chat or up to a finished reply, and sends nothing. The first one goes on as it was, with its queue
  and its draft.
- It has the messages, pictures, answers and recorded work. A reply that still runs stays behind with its message, and a question that waited is
  closed.
- Its first reply knows all that the agent knew up to there, or says that it goes on from the saved messages.
- Forked at an earlier reply, it goes on with the model and settings that reply ran with.
- It works on the same files, in the same worktree if there is one. A fork of a chat without a folder gets a new, empty one.
- A fork never goes on by itself after a limit or a stop that caught the chat it came from.

## Import

**The desktop.**

- Chats that Claude Code and Codex saved on this computer and in its WSL, from the terminal, an editor or their own apps, can be brought in. Each is
  listed once.
- **The original is never changed.** The first reply here goes on in a copy with all the agent knew, and the original stays in its app.
- A chat comes into History with its replies, work, pictures and edits. It goes on with the account that made it, where that is known and connected.
- It runs where its folder is: one from a WSL folder in that WSL. One whose folder is not here can be read, and the list says what is missing.
- Of the Claude app only its list of chats is read, never its settings or its sign-in.
- An imported Codex chat keeps the tools it began with, so it can't show visuals or files, nor ask by the app's own questions.

## Compaction

- `/compact` and the view of the context compact a Claude or Codex chat at rest, once its account has answered in it and while no rewind can be
  undone. Claude takes a word on what to keep. The button leaves what is in the message box.
- **It counts only once the CLI confirms it.** One that was not confirmed says so, and the size after it is measured, never guessed.
- It shows as one quiet line where it happened, also where the CLI began it by itself. What the chat left running goes on, its Monitors and commands
  in the background, and the summary names them.
- After it a Claude chat still follows its instructions, and can still show files and pictures.
- **The size at which chats compact by themselves is their user's:** a default for new Claude and new Codex chats on every device, and one for each
  chat. A chat that exists keeps its own. Automatic leaves it to the CLI.
- **Compacting idle chats is off until it is turned on,** on each computer for itself. Then a Claude chat of the chosen size compacts once at rest,
  some 54 minutes after its last request and before the provider forgets it, which costs far less than the next message would without it. It is off
  from the start because a compaction loses what its summary leaves out, and pays only where the chat is gone on with after the hour. It comes with no
  alert and no dot, and never to a chat with a message waiting, a rewind to undo or an account at its limit.

## What goes on by itself

- **A reply ends when its work is done, not when the agent stops writing.** It waits for sub-agents, for Claude's own workflows and for commands the
  agent says it needs, and goes on with what they report. Servers and watches keep no reply open. Claude.
- While it only waits, the next message goes at once, and what the reply waited for goes on under the new one. A message that would have to end that
  work, as for another account, waits for the reply instead.
- Stop also ends what a reply waits for, and the agent does nothing more after it.
- **What an agent does between two replies shows.** A watch that saw something, a command that ended or a message of another chat becomes a reply of
  its own, under what began it. It brings the chat back from History, and a rewind can no longer be undone. Claude. Unseen stays only what a
  workflow's orchestrator does between its replies, and a turn that begins as its user sends a message. Only a computer with **1.x** misses one that
  begins in the first seconds after a reply, such as the answer to the second of two messages that came at once.
- A chat with a watch at work has not finished, and tells of its end only once that is over ([Notifications](notifications.md)).
- After a usage limit a chat can go on by itself ([Usage](usage.md)). One that a stop of the app or the computer cut off goes on only as its user says
  so ([Desktop](desktop.md)).

## How a chat runs

- Agents have full access to the computer and ask for no approval, but in Plan ([Questions and plans](questions-and-plans.md)).
- **On a Mac** they find in **2.0** the programs its user installed, such as Homebrew's, node or a newer Git, as a terminal there does. What came since
  the app started they find once it is started again.
- A choice made while a reply runs is the next one's. Each reply keeps what it ran with.
- New chats begin without Fast, Persistent, a JSON shape and instructions of their own, whatever the last one had.
- **Fast** is a wish: it costs more, and the provider may still serve the usual speed. Where a Claude account can't have it, the app says why. A chat
  keeps it while a model without it is chosen.
- **Other models for when a Claude model is busy** are asked in the order their user gave. Left empty, those that the account's own Claude settings
  name are still asked. The app never changes a chat's model by itself.
- How much a Claude chat may think can be set for it, in tokens, or turned off with 0. Left empty, Claude Code decides. It is something else than the
  reasoning level, and forks keep it.
- **Instructions for every chat** are one text for Claude and one for Codex, on every device. Claude's begins with a text of the app's own, which can
  be changed or emptied, and a change reaches the chats begun after it. Codex's begins empty and reaches every chat with its next reply. Terminals and
  other apps are not affected.
- **Answers as JSON** of a given shape come exactly as the agent gave them, or the reply fails and says so. Claude and Codex.
- Titles and usage readings run apart from the chats: without tools, and with none of a chat's settings or instructions.

**Persistent** (Codex) has the agent work on by itself for hours or days.

- It is the last of the reasoning levels. In **1.x** and on **the phone** a drag past the others stops before it, and it is chosen by resting there, a
  press or a key; in **2.0** a drag that reaches it chooses it at once ([plan](../plan.md)). It counts from the next message and is not remembered for
  new chats.
- What it finds comes as messages on the way, each with an alert. It asks without waiting, and rests between its checks without using the model.
- What the user sends goes to it at once and wakes it. Stop ends it, also while it rests.
- The computer stays awake for it, while its display may turn off (a server is left as it is). An update and a planned shutdown wait for its end.
