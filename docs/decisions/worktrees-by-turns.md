# Chats have worktrees by turns, and those of finished chats go

Holds in 2.0 since 29 December 2026.

**What was decided.** In a project whose user turned Reuse on, a chat that is finished gives its worktree back with all that was built in it, and the
next chat begins there. Everywhere else the worktree of a finished chat goes a day after that was used last, once the user agreed to a first clean-up.

**Why.** The owner: "I would go one step further and make this clean up but also offer an optional auto management of worktrees where we can reuse
worktree "slots" like we had in unreal bluevox project". They had 88 worktrees then, 81 of them of chats that were done and pushed, and each new chat
built the project from nothing: the core's tests take 3 min 33 s in a new worktree of this repository and 35 s in one that is built. Replayed over
the 74 chats they had in worktrees that month, eight worktrees would have done, and 60 chats would have begun in one that is built.

**What they picked,** from ways drawn in the app's own window, each played with their own chats:

| | Picked | Also drawn |
| --- | --- | --- |
| Where it is turned on and seen | a line for each project in Settings (1B) | a button as a chat starts, a page of who had which when, a gauge beside the project's name |
| When the next chat may have one | once its chat is in History and its work is pushed (2C) | as soon as its work is pushed and it rests, or after a rest one sets |
| Which free ones stay | while the disk has 50 GB free (3A), and for three days at most (3C) | a number of them, or until they are removed by hand |

- An open chat always keeps its own, which spoke for 2C. The other two need as many worktrees, since this user puts a chat away 4 minutes after its last
  reply in the median.
- Seven days were suggested. "Yes, but can reduce to 3 days": builds are large, and three of their chats held 46, 78 and 121 GB of them that day.
- The one unused longest is taken first, and not the one used last, as the Unreal project does it: a chat that goes on then mostly finds its own as it
  was.

**Why a chat's folder has two names.** What is built in a folder holds its name, so a worktree has to keep its own, whichever chat has it. What is
saved of a chat holds the name of its folder as well: links, files edited, notes other chats read, copies on other devices. So a chat keeps the folder
it was given as it began, for good, and that leads to the worktree while the chat has one. Its CLI works by the worktree's real name, and what goes
through its pipe is told apart. A chat that carried the worktree's name would point at another chat's files the day after.

**What was turned down.**

- To move a chat's folder to the new worktree in all that is saved of it: no list of the places that name it would ever be whole.
- To have a chat wait for a free worktree: a new one is made instead.
- To make a new one as soon as something is at each free one. A virus scanner reads what was just written, and is gone within the second for which the
  chat looks again. A new one takes 1.7 s to make here, but then the build begins from nothing.
- To remove what is ignored along with the worktree. In 60 of those finished chats it was notes and reports, 6 GB of them. It stays with the chat.
- To tell what a build made by the name of its folder. `out` held 255 MB of measurements in 15 of them, and `target` and `node_modules` nearly all of
  the rest, both of which prove themselves. So a proof is asked for, and what has none is the chat's. What somebody wrote by hand into a folder that
  proves itself counts as built all the same, as it does for whoever cleans a build.
- To take whatever is finished as Clean up is pressed. It takes what its dialog named, and one that a chat went on in meanwhile stays.
- To count a branch whose remote is gone as pushed. Commits made after that were never anywhere else. It counts once merging it into the remote's own
  branch would change nothing, as after a merge that made one commit of all.
- To take a yes for an agreement to lose whatever is there. A file can come in while the question is open, and until the folder is gone: seven rounds of
  checks each found one more moment for it. So what one agrees to is what lay there as they were told, and a worktree is looked at once more after it
  was moved aside, where nobody comes to it. The question's own mark says what that was: noted beside the worktree, a second question took the place of
  the first one's. So a reply is stopped before the chat goes, and the question comes again where there is more by then. To let
  what the reply wrote go along unasked was built three times, and each time somebody else's file could go with it.
- To note which files the app left in the folder that a finished chat kept, to tell them from what somebody saves there. Each time such a list was
  taken anew, a file that had come meanwhile was on it. Git ignored all that the app leaves there, so every file there is told of but those Git ignores
  by the rules of the chat's last commit and of this computer. To have Git list the others itself was no way either: it says nothing of a repository in a folder of the
  project's, nor of what lies in the place of a submodule, and goes by a rule somebody wrote since.
- To go on without a record that cannot be read. Its chat may have any of them, so no free one is taken or removed until it can.
- To give up what lies in one the app was handing to a chat as it ended. Git leaves half of a checkout then, but what somebody wrote there since looks the
  same. So the chat gets another where Git does not go on by itself, and the first stays as it is, told of as holding files.
- To look into submodules. Each is a repository of its own that Git keeps within what it keeps of the worktree, so that its commits, tags and stashes go
  with that, and Git tells of them only in part. Four rounds of checks each missed something in there. So a worktree into which one was brought stays,
  and only its user removes it. No project of theirs has any.
- To tell a worktree by its folder, its repository or what Git calls it. Git gives one that is put where it took another away the very name of that. So
  the app leaves a mark of its own in the folder Git keeps of each it makes.

- To believe Git's own list of what changed. It goes by the size of a file and the second it was written in, takes a file for what a filter makes of it,
  looks at none it was told to pass over, and on Windows goes through a link to a folder as if what that leads to lay there: through one that an agent
  had put in the place of a folder a removal reached another repository. So the app looks at these itself, and nothing it does goes through a link.
- To leave links in the packages of a project as they are. They are found by a walk through what was built, a second or so in the background, and each
  that leads out of the worktree goes as its chat lets go of that. The next chat installs that package anew, rather than work on somebody else's.

**What is open.** As a chat comes back to another worktree, a script of its agent's that has the old path within is not seen, only a call that names
it. Nor is a server of tools that is told to run in the old folder by its own settings. A disk that is mounted in a folder of its own outside `/mnt`,
`/media` and `/Volumes` is not told from a folder somebody emptied. Where the app ended as it removed a worktree, the rest goes as it starts again, but for files that are newer than that: one somebody moved in there
meanwhile, with its old time, is not told from the rest. The worktrees of comparisons are none of these ([plan](../plan.md)).
