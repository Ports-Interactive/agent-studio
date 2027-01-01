# Branches, worktrees and comparing

What whoever uses the app can count on about where a chat works in a git repository, and about one task that several runs do. A change that breaks a
line here is a fault, unless the owner asked for it. **1.x**, **2.0** and **the phone** say where a line holds; without one it holds in all three.

## Nothing of yours is lost

- What a chat changes in a worktree of its own stays apart from your folder and from other chats. Your folder keeps its branch and what is not
  committed there.
- **The app removes only what it made.** A folder, a branch or a worktree of somebody else stays, wherever it lies, and nothing is followed through a
  link out of a worktree. (**1.x** does not look again at the place of a worktree that it removed before.)
- Deleting a chat removes its worktree. The question before names the uncommitted files and the commits on no branch that go with it, and is asked for
  them also where **2.0** was told not to ask before it deletes. Work that came in after the question keeps the worktree, and you are told. In **2.0**
  the chat's reply is stopped first, and where there is more by then the question comes again, before anything is deleted. A file you put into the
  folder that a finished chat kept is named too.
- A chat that was deleted on another device takes its worktree along only where that holds nothing.
- The branch made for a chat stays as long as it has commits that nothing else has.
- A worktree stays while another chat works in it, as a fork does, and while a reply runs in it, in **2.0** whichever device asks to remove it, and
  also where a link leads there. Is its own chat deleted meanwhile, it is that other one's, with all that lies in it. While its chat is in History it
  stays too, but in **2.0** where you [had them cleaned up](#cleaning-up-and-reusing).
- **2.0:** where you moved or deleted a worktree's folder yourself, what Git keeps of it stays while that may be nowhere else, such as what is staged. A
  reply that needs its place or its branch says so, and what to run to go on without.
- Remove worktree frees the disk and keeps the chat. It says what would be lost. The chat's next message makes the worktree again, on the branch it
  was on.
- **None is begun that cannot fit.** Within seconds, before anything is written, you hear how much it needs and how much is free.
- Worktrees never lie in your repository. They go to the app's own folder, or to one you choose in Settings on that computer, on a disk with room;
  those of a WSL distribution stay inside it. Those made before stay where they are.
- What an app that ended while it made one has left is taken up or cleared by itself. One in which no chat works goes as the app starts, unless it
  holds work.

## Cleaning up, and reusing

All of this is **2.0**, for the worktrees of the computer you sit at, in Settings, This computer.

- You see which worktrees each project has: whose chat is in one and what it does, or since when it is free, what it takes, and what it holds that is
  nowhere else.
- **Clean up** removes those of finished chats, once you saw how many and what that frees, and none it did not tell of. A chat is finished once it is
  in History and its work is committed and pushed, merged there, or on another branch. From then on they go by themselves, a day after their chat was
  used last. Before you agreed to that first time, none goes by itself.
- **Reuse** is off until you turn it on for a project. A new chat there begins in a worktree that is free, with all that was built in it, the one
  unused longest first. No chat waits for another to be done with one: where none is free it gets a new one. Where a program is in each free one
  just then, as a virus scanner can be, it looks again for about a second.
- An open chat keeps its own. It is free for others once the chat is finished.
- Free ones go after three days, and sooner while their disk has less than 50 GB free, the one unused longest first. You choose both numbers.
- **Nothing is taken or removed in which a chat or a program works, which holds a file that nobody committed, or which you keep** (Keep this worktree,
  in the menu of a chat's branch, or Keep in the list). What Git or the app cannot tell of stays, and the card says why where that holds up all of them.
- One into which a submodule was brought stays its chat's too, whatever it holds: it is neither reused nor cleaned up unless you remove it.
- What a chat set up there for itself is not handed on. One whose agent had Git leave folders of the project out is passed by and goes in its time, and
  a link that leads out of the worktree, as to packages that are installed elsewhere, goes as the chat is finished.
- What a link in a worktree leads to is never touched, whatever becomes of the worktree. One that was locked with `git worktree lock` stays while it is.
- While the disk they are on is not plugged in, none of them counts as deleted: a chat that has one there says so, and gets no other. On a disk that
  has no folder links, such as one with exFAT, none is reused, which Reuse says as you turn it on.
- New chat in it, on a free one, is for that very chat: until you send or discard that, or the app starts again, nobody else gets it and it does not
  go. Remove tells what lies in it at that moment, and takes no file you were not told of as it was.
- What Git ignores and no build made, such as notes, reports and an `.env`, stays with its chat, and is there again in the next worktree it has. A
  build made what lies in a tool's own folder, such as `node_modules`, in one that says so itself, or in one beside the file it was built from, such as
  `target` beside a `Cargo.toml`, whoever wrote it there.
- A chat whose worktree went is as it was. Its next message has one again, on the branch it was on, and its agent is told where. A saved screen, an Undo
  or a file named in a draft goes to that one as well.
- A call that still works in the old folder is refused: for Claude everywhere, and for Codex on Windows as long as it runs the app's hook. Codex on
  other systems and Gemini are only told, but for their calls of the app's own tools.

## Where a new chat starts

- In a folder of a git repository you choose the branch, and whether the chat gets a worktree of its own. Both work for folders on your other
  computers too, and from the phone.
- A worktree starts at the branch as far along as this computer knows it, its remote's included, with the files that `.worktreeinclude` names, such as
  `.env`, and without what is not committed in your folder. The app fetches nothing by itself.
- Whether you wanted a worktree is remembered for each folder, on each device. A draft keeps what was chosen for it, whatever other chats choose
  meanwhile.
- **2.0 and the phone:** the branch you chose last in a folder is remembered too. Without a worktree that holds only while the folder is still where
  it was as you chose, so no chat takes the folder from where you or an agent have put it since. **1.x** begins with the branch the folder is on.
- **2.0 and the phone:** what you chose is never passed over. Where the folder cannot be read, or the start fails, the message stays in the box with
  the reason. **1.x** starts the chat in the folder itself where it could not read its repository.
- **2.0:** a branch that is there no more by then is such a reason: nothing starts on another in its place. One you have made for a new chat is that
  chat's, whatever you go on to meanwhile, and a message sent before it is there waits for it.

**Without a worktree** the first message puts your folder on the branch you chose.

- Uncommitted changes stay in the folder. Where they are in the way you are asked: stash them, commit them, or discard them, which is asked twice.
- You are asked also where other chats reply in that folder. Cancel keeps the message and changes nothing.
- A switch that fails leaves the folder as it was. An unfinished merge or rebase is never touched.
- A branch that another worktree has is worked on there, together with the chat it was made for.

## A chat in a worktree

- **2.0 and the phone:** it shows at once as you send, as any chat does, with no word of a worktree, where the computer that has the folder runs a 2.0
  newer than 2.0.4. With an older app there, 1.x among them, the message stays in the box as in 1.x. That is made before its first reply begins. Where
  that fails, the reply says why, and Retry makes it anew. Stop leaves the worktree to the next message.
- **1.x:** the message stays in the box until the worktree is made. You can call it off, or go elsewhere meanwhile.
- All the chat does works in the worktree: its agent, commands you run, the files you name, the files it edited and their Undo.
- Its agent knows that it works in one, and is told to leave the folder it was made from as it is unless you ask for something else.
- The sidebar has the chat under the folder it was started in, and a new chat from there starts there. A fork of it works in the same worktree.
- **2.0:** a chat that has begun can move to a worktree, and its folder to another branch or a new one. What was not committed stays in the folder,
  and the conversation goes along.

## One task by several runs

- Each run is a chat of its own with the same message, pictures and folder. Only the agent, account, model and reasoning differ, or nothing at all:
  the same run can go several times. No run knows of another, and each costs what a chat of its own costs.
- In a project every run begins from the same picture of your folder, with what is not committed and new files, without ignored ones. Your folder,
  your index, your stash and your branches stay as they are.
- Runs in a project start on the computer that has it. From the phone and for other computers a comparison works without a project, and each run then
  has an empty folder of its own. What cannot be compared says why and keeps the message.
- They start together, or each once the one before has ended, also with no window open. One that waits can be started at once.
- **There is no judge and there are no scores.** You read the runs, and pick one at most.
- Apply puts what the picked run changed into your folder as uncommitted changes, all of it or nothing. You see the files first. The run and its
  branch stay.
- The lists, the count and the alerts take a comparison for one chat: it tells you once, as its last run ends, and at once what a run asks.
- Each run can be opened by itself and goes on as any chat.
- Remove worktrees keeps the chats, and says that every change in the worktrees goes. Both it and Apply work on the computer that made them.
- Deleting a comparison, or moving it to History, takes every run. **Deleting takes their worktrees and branches with all that is in them,** which the
  question does not say yet ([plan](../plan.md)).

## Pull requests

- **2.0** shows the pull requests of a chat's branch and those its replies made, as GitHub's own `gh` tells them on the chat's computer. Its login
  stays there: the app sees no token of it.
- Nothing is changed on GitHub but by your press, and a merge asks first. The question waits for how the pull request stands at that moment, and says what
  is another than it showed. Once it can't be read any more, it can't be merged. Right before the merge that is checked once again: with another last
  commit, or into another branch by then, nothing is merged. GitHub itself is held to the commit alone: one that is sent into another branch in the
  moment after that check goes there. No WSL distribution is started only to look.
