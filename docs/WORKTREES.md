# Branches and worktrees

A new chat in a git repository chooses the branch it starts from, and whether it works in its
folder or in a git worktree of its own, as Claude's desktop app offers (requested 2026-12-06: "Add
support to specific if the agent should start by a branch or a worktree like we have in the claude
code app"). In a worktree, what a chat changes stays apart from the folder and from other chats, so
several chats can work on one repository side by side.

The controls are `src/lib/components/ChatStart.svelte`, in the composer's row, the dialogs
`SwitchBranchDialog.svelte` and `WorktreeDialog.svelte`, the start itself `prepareStart` in
`src/routes/+page.svelte`, and what devices and computers say to each other
`src/lib/chat-worktrees.ts`. The computer that has the folder does the work, in
`src-tauri/core/src/worktrees/branches.rs` and `chats.rs`, over the git and WSL handling that comparisons
use (`src-tauri/core/src/worktrees.rs`, [COMPARISONS.md](COMPARISONS.md)). In 2.0's window they are
`native/src/worktrees/`.

## Choosing

**Branch**, one button in the composer's row of a new chat whose folder is in a git repository,
where Claude's desktop app has Worktree, in the row under its prompt box, opens a popover with the
branches and, below them, **Worktree**, a checkbox that leaves it open. Both were in the toolbar
until the user found it "too cluttered" the same day, then two controls of the row until they
asked: "make it just one button where when we click on it, it expands into a dropdown/popover". It
is the last of the row's tools, after Templates (requested 2026-12-07: "move the worktree/git
button to be the last one from the left row"; it followed Compare until then), and a chat in a
worktree shows its icon in the same place. The button is its icon alone, as the row's other tools
are: a branch, or a worktree's folder while Worktree is on, wearing the accent while Worktree is on
or another branch than the folder's is chosen, and naming where the chat starts on hover (Branch ·
main, Worktree from main, or Commit · a1b2c3d for a folder on no branch). Tab goes from the list's
field to Worktree, Shift+Tab back, and Tab again on past the button, to Model. The popover opens
above the row, over the message.

Branch starts as the one last chosen in the folder ([below](#what-is-remembered)), and before any
was, on the one the folder is on, or its commit when it is on none. Its list has the
repository's branches and its remotes' as last fetched, one entry a name: the folder's own, the
repository's main one, then the most recently committed. Beside a name it says Current, Worktree
(another worktree has it, whose folder shows on hover) or the remote that has it, when the
repository has none of its own. Typing finds branches by any part of their name. The list is read
when the chat shows the folder, when it opens, when the reader returns to the window and as the
chat starts; nothing is fetched.

Worktree is off unless the last new chat in that folder turned it on, which each device remembers
(`preferences.worktreeFolders`). A draft keeps both choices, one that chose no worktree following
its folder's last choice, and another folder or computer has its own.

Neither shows for Standalone chats, for a folder outside git, ignored by its repository or in one
without a commit, for workflow chats, while Compare is on (its runs have worktrees of their own),
or for a computer whose app does not answer about repositories.

## What is remembered

A new chat begins with the branch last chosen for one in its folder, as it does with the model last
chosen (requested 2026-12-26: "Save/keep the latest branch I selected when creating a new
chat/session"), with Worktree on or off (the same day: "I would like to change the branch even with
worktree off"). Until then each began on the folder's own, so whoever starts one worktree after
another from a branch the folder is not on had to choose it every time. Each device remembers it for
each folder (`preferences.branchByFolder`), as it is chosen and whether or not that chat is ever
sent, by its name. One the repository has no more gives way to the folder's own until it comes back.

- **In a worktree** it holds wherever the folder goes.
- **Without one** the chat's first message puts the folder on it, as on a branch chosen for that very
  chat, and asks first where that does ([below](#starting-on-a-branch)). It holds while the folder is
  still where it was as the branch was chosen (`on`, its branch or commit): no new chat takes the
  folder from where its reader, or an agent, has put it since. Once a chat has put the folder there,
  the folder's own branch says where the chats without a worktree start.

A message sent before the folder's repository was read waits for the reading, which alone tells where
the folder is. Where it cannot be read, a branch or a worktree that was asked for is not passed over:
the message stays in the composer, with the reason. A folder that turns out to be in no repository any
more starts its chats as they are, since nothing of this shows for it.

A draft goes on from the branch it began with (`lastBranch` of its scratch chat), whatever is chosen
for others meanwhile, through a restart and on other devices too.

The rules are `askedBranch` and `asLastBranch` in `src/lib/chat-worktrees.ts`, and `asked` and
`as_last` in `native/src/worktrees/repository.rs`, with the same tests.

## Starting on a branch

Without a worktree, sending the first message puts the folder on the branch chosen, when it is on
another, as `git switch` does: a remote's branch becomes one of the repository's own that follows
it, and uncommitted changes stay in the folder. A chat that asks for no branch changes nothing.

- **Changes in the way.** When the switch would overwrite uncommitted changes, a dialog says how
  many files and lines they are, and the reader stashes them (untracked files too, as "Agent Studio:
  before" the branch), commits them as WIP on the branch they leave, or discards them, which is
  confirmed once more. Cancel keeps the message and starts nothing.
- **Chats replying in the folder** would find it on another branch, so the dialog asks first.
- **A branch another worktree has** cannot be checked out twice: the chat works in that worktree,
  with the chat it was made for when Agent Studio made it. The branch of one that a chat is yet to have, or
  could not get so far, is that worktree's as well, in the list too (`own` in `chats.rs`): the second chat
  starts there at once, and its reply waits for the worktree or has it made anew, from the same branch as the
  first was to. The folder stays on the branch it is on. One that is being removed just then, as with its
  chat, is refused until that is over (`Makings::is_busy`).
- **An unfinished merge, rebase, cherry-pick or revert** is refused, and so is a branch without the
  chosen folder.

A switch that fails leaves the folder as it was: files the other branch had already written, as when
a program holds one of them open, are brought back, and so is what was stashed or committed.

## Starting in a worktree

With Worktree on, the first message starts its chat in a `git worktree` on a branch of its own, called
`agent-studio/` and the message's first words with the start of the chat's id, such as
`agent-studio/fix-the-login-1a2b3c`. It starts at the branch chosen, or where its remote has it when
that is further along as last fetched, and follows no remote branch. The folder keeps its branch and
its uncommitted changes. Files the repository's `.worktreeinclude` names, such as `.env`, are
copied, as Claude Code copies them, each beside the worktree first, so that no half of one is ever in
it.

Worktrees live in app data, `worktrees/<repository>/<name>` (`~/.local/share/<identifier>/worktrees/`
inside a WSL distribution), never in the repository, where a dev server watching it would react.
Settings → Worktrees can keep new ones on another disk instead (below).

### The chat shows at once

A press on Send shows a chat in a worktree as any other, with its message and its reply under way
(requested 2026-12-28: "When creating a worktree or a chat, can it be immediate, so it feels more
responsive? (you can still create the worktree in the background, and just show it as loading (doesn't
even need to show a special status, it should be similar to the booting up a new session))"). Until
then the message stayed in the composer, under Making the worktree…, for as long as git took: seconds
for a repository of a few thousand files, minutes for one of many GB. Its reply says nothing of a
worktree, and looks like any whose CLI starts.

- **The chat is an ordinary one from its first moment.** Beside its branches, the computer that has
  the folder tells where a chat's worktree of it goes (`apart`: what stands before and after its
  name), and a window knows that name, from the message and the chat's id (`named` in `chats.rs`, which
  2.0's window calls, and `worktreeAt` in `src/lib/chat-worktrees.ts`). So the chat has its folder and its
  `worktree` as it is made, for good, and is saved, synced and sent as every other. A message sent
  before a window has read the folder's repository for the first time waits for that reading, some tenths
  of a second, and for nothing else.
- **Its first reply has the worktree made.** The reply's request says what the chat asked for
  (`own_worktree`; where an app of before does not, the saved chat does), and the computer that runs it
  makes it before the CLI starts, beside what a reply reads first (`worktrees::for_reply`): it counts as
  the reply's start-up. It makes one only under the name of that id and in the folders the app keeps
  worktrees in, the ones it removes them from, and finds out about the branch, the folder in it and the
  room before it writes anything (`plan`). Whatever reads the chat's folder there meanwhile, such as its
  files, a console, Model context or its branch, waits for it (`making::ready`), and for up to three
  seconds for it to begin, since the chat shows a moment before its reply does.
- **One thing of a worktree goes on at a time** (`making.rs`): having it there for a reply, making it for a
  window that asks for one, removing it. Each finds it as the one before left it, and goes on though
  nobody waits. So it is made once, however many ask; Stop ends the reply at once and leaves the worktree
  to the chat's next message; a chat that is deleted, however soon, takes it along once git let go of it;
  a message sent while a large one is being removed has it made again after that; and a chat that is
  moved to a worktree twice gets one. Its place in that order is taken as the reply begins, before anything
  is waited for. A chat that works in none of these folders waits for none of it.
- **It stays while a reply works in it** (`Makings::hold`), whichever device asks to remove it. As a chat
  is deleted its own reply is stopped, and what the worktree holds is looked at once that has ended. Where a
  reply still works in it after 15 seconds, as of a chat that has it for its folder alone, the worktree is
  kept, and the window says so.
- **Its folder is its own.** The app makes it itself, and only where there is none, before git fills it
  (`make_folder`), and clears what a checkout that failed left there, but nothing git refused to go on with.
  Of two chats whose ids begin alike, and their messages as well, one gets the folder, and the other is
  told that it is another chat's. A folder of which this computer has no record is worked in only where
  it is a worktree of the chat's repository.
- **One that could not be made** ends the reply with the reason: git's, that its branch is gone, or
  that it does not fit. Retry or the next message has it made anew.
- **An app that ends while git works** goes on at the chat's next message with a worktree that git
  finished by itself, waits for one git is still at, and makes anew what it left half done. Whether git is
  still at it Linux and macOS say (`is_in_use`), and Windows moves no folder a program works in. What stands
  there is then the app's only while the worktree's record says that it was being made (`making`) and git
  answers there for that repository and branch (`stands`). Anything else, as what somebody put where a
  worktree was removed, stays: the chat's next message says that it is there, and deleting the chat
  leaves it, another worktree of the same repository with its files too, as it does what is of another
  repository where one was. What names of its own the app uses beside a worktree, `<name>.removing` and
  `<name>.copying`, it takes for its own, and what is left aside by an app that ended goes with it.
- **Git that never comes to an end**, as at a filter that hangs, keeps the chat's next message waiting
  too, and its worktree from being removed, until git ends or the app does. Stop ends the reply, and
  another chat works on beside it.

An app of before 2.0.5 does not tell where a worktree goes, so a chat on such a computer starts as
every one did: the composer says that the worktree is being made, with Cancel, which removes what was
made. The reader may leave the chat meanwhile, which then starts out of sight, and a failure keeps the
message and says why. A folder that is put on another branch still comes before its chat as well,
since that may have a question for its reader, and so does Move to a worktree, in the menu of a chat's
branch in 2.0: a chat that cannot have one stays where it is.

The window that would hold a new chat until its computer said where it works was tried first that day
and given up: a chat that shows, but is neither saved nor synced and has no folder yet, met everything
else a chat can do in the meantime (its drafts, its queue, Stop, Retry, a fork, a restart), and two
reviews found 38 faults, nearly all of them there.

## Room for worktrees

A worktree is a whole checkout of its commit, the files Git LFS stores included, so a repository
of 33 GB takes 33 GB a worktree (reported 2026-12-07, when three runs of a comparison in an Unreal
project copied for minutes until C: was full, then showed git's line for each file it could not
write). Before a chat's worktree or a comparison's are made, the computer measures one checkout
from git (`src-tauri/core/src/worktrees/room.rs`): the sizes `ls-tree` reports, each Git LFS pointer
read with `cat-file --batch` and counted at the size of the object it names, every file rounded up
to 4 KiB blocks. It compares that, times the worktrees to make, with the free space where they go:
the disk's, and in a WSL distribution the less of the distribution's own and that of the Windows
drive holding its virtual disk (the `BasePath` Windows registered it in), which grows into it.
Worktrees that cannot fit are refused in seconds, before anything is written, with what they need
and what is free, and, on this computer's own system, that Settings → Worktrees can keep new ones on
another disk. A measurement that fails decides nothing. Git's own failures name a full disk once
and, past three reasons, count the rest (`git_error`).

Settings → Worktrees, on the desktop, shows where new worktrees of this computer's own system go,
with Change, which opens the folder picker on this computer, and Default. In the folder chosen the
app makes `agent-studio-worktrees` (or uses the folder itself when it has that name) and keeps
everything there, so nothing it makes mixes with the user's own folders. A folder that is not
there or is inside a git repository, whose checkout would hold the worktrees, is refused with the
reason, in the picker. The choice is the computer's own, in app data `worktree-folder.json`, never
synced or exported; WSL distributions keep theirs in the distribution. Worktrees made before stay
where they are, and they are still removed from there: a removal reaches the app's own folder and
any `agent-studio-worktrees` above the worktree, and nothing outside them (`made_here`). The window
that changes the folder forgets where it was at once; another device learns it as it next reads the
repository, and a chat it starts before that goes where they were kept until then. A chat that has begun
stays with the disk it began on, also where that had no room for its worktree.

## The chat

A chat in a worktree is an ordinary one whose folder is the worktree's copy of the folder chosen, so
its CLI, console Run, Model context, mentions, Files edited and Undo work there without knowing
about worktrees. Files mentioned in its first message become the worktree's. The optional `worktree`
of the conversation (`{id?, folder, branch, base?}`) keeps the folder it was started in, which is
where the sidebar lists it, under that folder's icon, and where a new chat from it starts. The
composer's row shows the worktree quietly, a worktree's icon naming its branch and folder on hover;
a phone's has no room for it.

Its replies read one line about it from the computer's own record, never from the window
(`chats::note`): the worktree, its branch, what it started from, and to leave the checkout it was
made from as it is unless the user asks otherwise.

A fork works in its source's worktree. `worktree` never changes, so a copy of the chat that comes
back without it, through an older relay or app, gets it back (`sameOrigin` in `src/lib/sync.ts`,
and the relay's own).

## Removing one

A worktree stays until its chat is deleted or its reader removes it; moving a chat to History does
neither.

- **Deleting the chat** removes it. The confirmation first says what would go with it, uncommitted
  files or commits on no branch, and whether its branch stays. Work done there after that keeps
  the worktree, with a notice. When a chat is deleted on another device or with its workflow, its
  worktree goes only if it holds nothing.
- **Remove worktree** in a chat's context menu, once confirmed, removes it while the chat stays. The
  chat's next message makes it again, on the branch it was on. Its CLI ends with it, so an idle
  compaction, which that CLI's prompt cache is for, does not.
- A worktree another chat works in, as a fork does, stays for that chat.

The branch made for it goes too unless it holds commits nothing else has. The folder goes whole or
not at all, and no link in it is followed out of it. One that a program still uses is tried for 15
seconds, and, when its chat is gone, again as the app next starts, unless a reply worked in it since or it
holds work by then that nobody was asked about (`finish`). As the app starts, worktrees no chat works in go too, such
as one that was made as the window closed, unless they hold work or are less than an hour old (`prune`):
1.x's window asks for that, and with 2.0's window or none the app does it by itself (`let_go` in
`src-tauri/core/src/server/serve.rs`). A chat in History is still a chat, so its worktree stays.

## Other computers

The computer that has the folder keeps a record of each worktree it made in app data
`chat-worktrees/<id>.json`, so a window names a worktree by its id, never by a path. The one path it
says is that of a chat whose worktree is yet to be made, which its computer takes only as described
[above](#the-chat-shows-at-once). Other devices
ask it through the relay's `repository` job, checked strictly by the relay and by that computer
(`repositoryRequestSchema`), and only once its heartbeat says `repositories`, which needs both its
app and the relay to know of them.

## Not yet

- Fetching before a start.
- Submodules, which git leaves empty in a new worktree.
- A setup command, such as `npm ci`, before a chat starts.
- Workflow steps that start in worktrees.
- In 1.x's window and the Viewer: making a new branch to start on, and moving a chat that has begun
  into a worktree, both of which 2.0's window does.
