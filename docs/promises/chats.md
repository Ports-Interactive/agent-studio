# Chats

What whoever uses the app can count on as they write, send and wait. A change that breaks a line here is a fault, unless the owner asked for it.
**1.x**, **2.0** and **the phone** say where a line holds; without one it holds in all three. The list of chats is in [sidebar.md](sidebar.md), what a
reply shows in [replies.md](replies.md).

## What was written is never lost

- What is written and not sent stays with its chat, with its images and what it names: over another chat, a page of settings, a reload, a restart and
  an update. Only sending it, emptying the box, discarding it or deleting the chat takes it away.
- It is saved a few times a second while one writes, and at once as the window loses the keyboard, is hidden or closes. No draft is too long.
- **Every device of the workspace shows it** a moment later, a draft in an open chat as well as a new chat that was never sent. What was sent, emptied
  or discarded on one goes on all of them.
- What two devices wrote apart is put together, the other one's text first. Neither writes over what it has not seen.
- Drafts are never in the workspace, its exports or its sync. They are on each device and in a store of their own on the user's relay.
- A device that was away gets no draft back that was sent or discarded meanwhile, for a month.
- An image shows on the other devices once it is on the relay, and the text waits for none. One that could not go there stays on its device and is
  tried again by itself.
- **2.0:** a message stays its box's draft until its chat or its queue is saved with it. One that nothing could save is back in the box, with the
  reason. In **1.x** and on **the phone** it stands in the chat, with the reason under it.
- What one writes in a chat that another device deletes stays in the box, for a new chat.
- **The phone:** signing out takes the drafts off the phone, and the next sign-in brings them back from the relay.

## New chats

- Every new chat is one of its own, and several can wait unsent in one folder. Each keeps the text, the computer, the folder, the agent, the account,
  the model and the instructions chosen for it.
- Another folder or computer takes the text along. One left empty goes by itself.
- A new chat begins with the agent chosen last and the model and reasoning last chosen for it, in the folder used last or the one whose + was pressed.
  Only what its user picked counts for that, on this device, and never what the app chose by itself.
- After a start **1.x** and **the phone** go on with the new chat written last. **2.0** opens what was open, and goes on with that one where it was a
  new chat.
- **2.0:** what is sent while the agents are still looked for goes as soon as they are found.
- A chat goes by its first message until a small model of its own agent and account has named it from the start of that message. **2.0:** a name given
  by hand stays.

## Where a chat works

- A chat needs a computer and no folder. Its computer, folder and agent are fixed with its first message, but for a worktree of that folder
  ([worktrees.md](worktrees.md)). Its account, model, reasoning and instructions can change, for the next message, and earlier replies keep saying
  what they ran on. The instructions wait for a running reply to end.
- **Nothing is ever sent from somewhere else.** A computer that is off or an account that is signed out keeps the message in the box and says so, and
  a folder that is gone ends the reply with that error. No other computer, folder or account takes their place.
- **A chat without a folder, Standalone, has one of its own** on its computer, the same for every reply and after every restart, and all the
  instructions, skills and tools of its account. What its agent made there stays when the chat is deleted. It is on that computer alone, in no export
  and no sync. Chats from before 13 September 2026 go on in the folder they shared.
- No folder is a fence: agents have the whole computer, with or without one.
- A folder inside a WSL distribution runs inside it, with its own CLI and account, wherever it was chosen from. A chat that was saved with Windows
  running one stays so.
- Looking for a folder shows names, which are hidden and which are Git repositories. Nothing in a folder is read, made or changed. Another computer's
  folders can be looked through while its app is connected.

## Sending, and what waits

- Enter sends. On **the phone** it begins another line, and only the button sends. **2.0:** its user can have Enter begin a line there too.
- **2.0:** with a chat open, typing anywhere writes in its message.
- What a message goes with is what was chosen as it was sent. A later choice is the next message's.
- **While a reply runs, messages wait behind it,** as many as one likes, in the order they were written, on every device.
- The computer that runs the chat sends the first of them once the reply has completed, whichever device wrote it and even while that one sleeps, and
  each later one after the reply before it. Each goes with the account and the model that its writer saw chosen in the chat, or with what was chosen
  there since, on whichever device.
- Each goes once, and one that was taken back does not go, also where the connection broke or an app was closed right after.
- A Claude reply that only waits for work in the background gives way to the next message at once.
- After a reply that was stopped or failed nothing goes by itself: what waited is marked Not sent, and comes back into the box of the device that
  wrote it as the chat is opened there, the oldest first, ahead of what stands there, with its images. So does one that names files or apps chosen on
  another account. **2.0** and **the phone:** behind a reply that a restart or a crash cut off it waits, and goes after the chat went on
  ([desktop.md](desktop.md)).
- Any waiting message can be taken back into the box, on whichever device. One that was sent in that very moment stays sent.
- Messages that wait are in no export, and go with their chat as that is deleted.

## Steer: into the running reply

- A steer goes into the reply that runs, of any of the three agents, and never stops or restarts it.
- It stands in the chat as the user's own message where the reply took it: the work before it above, what the agent does next below. It stays there
  once the reply ended.
- Only what the agent took shows. What did not arrive is still in the box, with the reason.
- Codex takes images and what `@` and `$` name along. For Claude and Gemini a message with any of those waits for the next reply. With every agent so
  does one that begins with `/`.
- A steer is part of its reply: Rewind does not stop at it, and Retry takes it along.
- In Codex's Persistent mode nothing waits: what is sent reaches the agent as it works, and wakes it while it rests.
- **2.0:** a message that waits can still go into the running reply, and its user can have Enter steer.

## Commands, skills, files and templates

- **Choosing something from a list never sends it.** It changes the box alone, and what else was written stays.
- `/` finds the app's own commands and the commands and skills of the chat's agent, on its account, computer and folder. The app's own open what they
  name and send nothing to an agent. Gemini has these alone.
- A command that is not there, or not now, stays in the box and says why. It is never sent as ordinary text. Text that only has a `/` in it, or stands
  in backticks, is ordinary text.
- `@` finds files of the chat's folder for Claude and Codex, `$` Codex's apps that are connected and on. Both tell names only. For Claude hidden
  folders, those that builds make, and links are left out.
- A new chat without a folder has no files to name before its first message.
- What was chosen for Codex goes to it as that very file, app or skill, with this message and never again with a later one. After a change of account
  or folder it has to be chosen again, and the message says so before it goes.
- **Codex's own `/goal` and `/review`:** a goal is pursued turn after turn until it is reached, stopped, stuck or out of its budget. The chat shows it
  with the tokens it used, Stop pauses it, and it can go on or be cleared. A review looks at what is not committed yet, or at what is asked for after
  the command.
- **Templates** are texts with blanks, on every device and in the export. A filled one goes behind what is written, after an empty line, and is not
  sent. What was filled in is not kept, and is never read as another blank.
- A template changed on two devices is kept twice. One that was changed elsewhere while it was being edited has to be opened again.

## Images

- PNG, JPEG and WebP, from a file, the clipboard, or dropped anywhere on the chat. Anything else is refused by name. A file dropped beside the chat
  never replaces the app.
- As many and as large as one likes. They are sent as they came, neither made smaller nor compressed again, and a provider that takes less says so
  itself.
- An image can be opened large and taken off before it is sent, and a message can be images alone.
- They stay with the chat: when it is opened again, on every device, with Retry, with later messages, and inside an export. One that nobody has any
  more is counted there.
- Where they cannot be saved the message stays in the box with them, and says so.
- **2.0:** pictures of the user's other chats can be sent again.

## Reading

- Where a chat goes on another day, that day stands above its first message: Today, Yesterday, a weekday, then the date, by the clock of the device
  that shows it. Forks and imported chats have them too.
- **The phone:** the message box of an open chat rests as one line until somebody writes in it, with the button that sends beside it. A message that
  was refused stays in it, with its reason.
