# Replies

What whoever uses the app can count on in what a chat shows of its agent's answer and work. A change that breaks a line here is a fault, unless the
owner asked for it. **1.x**, **2.0**, **the phone** and **the desktop** (both windows) say where a line holds; without one it holds in all three.

How a chat follows its end, opens an answer at its top and comes back to its place is in [the rules of the chat
view](../../.claude/rules/chat-view.md). What an agent shows on purpose is in [files-and-visuals.md](files-and-visuals.md) and
[artifacts.md](artifacts.md), what it writes to other chats in [agents-and-chats.md](agents-and-chats.md).

## The answer

- **The answer is only what the agent came to.** What it said and thought on the way stands in its work, and is never told to a model as its answer. A
  reply that ended without one shows the last thing said on the way in its place.
- **If another model answered than the one picked,** the reply is headed by the one that ran, and says which it stood in for.
- **What a reply writes can do nothing to the app.** HTML in its text is never run, no picture is loaded from an address in it, and it can't draw a
  button of the app. Only a page made to be shown runs, [shut away](artifacts.md#what-a-page-can-do). A link opens a page of the web, at a press, in
  the browser.
- **Of a site a reply links to, only the icon is fetched by itself:** from the site, or from where the beginning of its front page says that the icon
  lies. The link's own page is never asked for, and neither link nor icon is saved. For the phone the relay does it, and never looks into its own
  network.
- **2.0** copies a whole answer at a press, as the agent wrote it.

## Code

- **Copy** stands on every block of code, also in what an agent said on the way and in a sub-agent's words, and takes exactly the text of the block.
- A block that is still being written has neither Copy nor Run, so half a command never runs.
- **Run** opens a console window and runs the block there at one press, without a question. It is there for commands of a shell, in the window of the
  computer that runs the chat, its WSL included. The phone, and a chat of another computer, have Copy alone. **The desktop.**
- It runs in the chat's folder or not at all, and exactly what the block shows: one that holds characters nobody can see is refused, with the reason.
- **The console is yours from then on.** It has your own profile, stays at its prompt with what the block left behind, and is never read or closed by
  the app.
- The agent does not hear that you ran something. Tell it where that matters.

## What the agent did

- **Everything the agent's CLI tells of is there,** each call and each word, however long the reply gets. Work from before October 2026 can lack some,
  and says so.
- **Nothing is called done that nobody confirmed.** A step or a call that never told its end is stopped or unconfirmed once the reply is over, also in
  the plan.
- **An opened call shows all there is of it:** the command, all it printed with its exit code, the pictures it saw, the pages it found, the lines it
  changed.
- **What a call returned is kept whole for as long as its chat is saved,** with no limit of size, number or age. A fork on the same computer has it
  too, and it goes with the last chat that has it.
- It stays on the computer that ran it, in no sync and no export. Any other device reads it from there, so only while that computer is on, and says so
  with a way to try again. ([Why](../decisions/results-stay-on-their-computer.md))
- **What a CLI shortens for its agent is whole for you:** a command that printed more than Claude Code or Codex hands on, and one that ran in the
  background. **2.0,** and the phone where that computer runs 2.0. 1.x shows what the CLI handed on.
- **An open command shows what it prints while it runs,** in 2.0, and on the phone where that computer runs 2.0: Codex's at once, Claude's after some
  three seconds, Gemini's only at its end. The agent is told none of it, and the command takes no longer.
  ([Why](../decisions/reading-along-with-a-command.md))
- **2.0 counts a run's tests as they end,** without a press: a square for each, blue until the run is over, red at once where one failed, and empty for
  those to come where the program says how many there are. It knows Cargo and nextest, Vitest, Jest, Mocha, Playwright, pytest, Go, Node and Deno. As
  far as a program tells: to an agent Vitest and Jest name only what failed, and of one whose output the agent's command holds back it shows how long
  the run took the last time. What the program sums up at its end is the last word, and which tests failed stands below with why.
- **A command that only reads says what it read:** the files with their lines, what was searched for and where, the folder, what Git was asked.
  Whatever is in doubt shows as a command, and the command itself is always one press away. Older chats show it too. **2.0 and the phone.**
  ([Why](../decisions/commands-that-only-read.md))
- **2.0** shows the pictures an agent looked at beneath the line that says so, eight at first, without a press. Elsewhere they are in the opened call.
- **2.0** adds to a running reply's work every three seconds or so at most, so that one can read along. In Customize, New steps come "As they happen"
  shows it at once, and the last lines of a running command too.
- **Thoughts are shown whole where the provider tells them.** Often it tells none, and then nothing stands in their place. Those of a sub-agent are
  not shown. 2.0 can fold or hide all of them.
- A reply that a usage limit stopped leaves its work open, since that is where one reads on.

## What goes on beside a reply

- **What still runs is listed with how long it has run,** whichever reply began it: under the chat's last reply, in **2.0** beside the chat in the tab
  Work. A server left for you reads as left running, never as a problem. Away from the computer that runs it the list is there only while a reply
  runs.
- Once such work ends, the reply that began it says how it went.
- **2.0** ends one command, Monitor or sub-agent of a Claude chat by itself, while all else goes on.
- How long it may run on is in [sessions.md](sessions.md).

**Sub-agents**

- **The app asks no agent to use sub-agents.** Starting one is the agent's own choice or your wish.
  ([Why](../decisions/no-one-asks-for-sub-agents.md))
- Each has a conversation of its own beside the chat: what it was asked, what it wrote and did, what it came to, with the model and the reasoning
  level its CLI names. It can be read while it works, afterwards, and on every device.
- What a sub-agent writes never gets into the answer.
- **2.0:** it opens in the place of its chat and reads like a chat: what it was asked, its work, and its report as the answer, with how it ended. A
  line under the head says that it is a sub-agent, and of which chat, and leads back there. A chat that an agent started has the same line in another
  color. From it one goes to all else that works for that chat now, and to what is over.
  ([Why](../decisions/a-sub-agent-opens-like-a-chat.md))
- **2.0: what you write on its page reaches the sub-agent itself** while it works in Claude Code, once the step it is at is done, with your pictures.
  It stops nothing. The agent that started it hears of it too, so that it does not take the change for a mistake, unless the app ends before that.
- One that is over, and any of Codex's, gets it through the agent of its chat, and the message box says so. Your words stand in the chat as a message
  about that sub-agent.
- **Nothing you write there is lost.** Until it was read it waits over the message box, where one press takes it back into that, and what a sub-agent
  ended without reading stays there. On another computer both need a release that knows of this, and the page says where one does not.

**Claude Code's own workflows**

- They run as one asks for them in the chat, or by the command of a saved one. Their phases and agents show while they run and stay with the reply.
- Their scripts belong to Claude Code and to the computer they are on. The app keeps no copy, and sends and exports none.
- Stop ends one with its reply, and nothing begins it again by itself. To pause one or take an old one up takes Claude Code in a terminal.

## Files, memories and skills

- **Each reply says which files its agent changed, with every line,** and so does the chat as a whole. There, changes of one file count as one, and
  what was changed back is gone. Of a Gemini reply only the names of the files are known, and a notebook (`.ipynb`) that Claude changed is missing.
- **Only what the agent's own tools for editing did is in it,** and not what a command, a program or you changed. In **1.x** and on **the phone** a
  reply without any says that none was recorded; **2.0** says that no file has changed, which can be wrong ([plan](../plan.md)).
- **Of files whose name says that they hold secrets no changed line is recorded,** only that they changed: `.env`, `auth.json` and `credentials.json`,
  private keys and certificates. What an agent read or printed of one is kept with that call, on the computer that ran it.
- Looking at changes never changes a file. Taking them back is in [sessions.md](sessions.md).
- What an agent wrote into its memory, or into a `CLAUDE.md`, stands apart from the files of the project, also in older chats.
- **2.0** also names the skills a reply used and counts the memories it opened, and each of them opens.
