---
paths:
  - "src/lib/{comparisons,chat-worktrees}.ts"
  - "src/lib/repositories.svelte.ts"
  - "src-tauri/core/src/worktrees.rs"
  - "src-tauri/core/src/worktrees/**"
  - "src-tauri/core/src/worktree-{include,own}.sh"
  - "native/src/{comparisons,worktrees}/**"
  - "native/src/chat/start.rs"
  - "native/src/settings/worktrees.rs"
  - "native/src/settings/worktrees/**"
  - "scripts/native-{worktree,reused-worktrees}-smoke.mjs"
  - "src/lib/components/{ComparisonView,ComparisonDialog,CompareRuns,ChatStart,WorktreeDialog,WorktreeSettings,SwitchBranchDialog}.svelte"
  - "docs/promises/worktrees.md"
---

# Comparisons, branches and worktrees

**Nothing of the user's is lost.**

- The app clears only what it made. It makes a folder itself before git fills it, a record is a chat's own only by its id, and what stands at the folder of a removed record counts as the app's only while the record says that it was being made. Anything else is somebody's: neither go on with it nor remove it.
- A failed start or switch leaves the folder as it was. A switch of the folder's branch asks first where uncommitted changes are in the way or chats work there.
- Deleting a chat removes its worktree, and its question names the uncommitted files and loose commits that go. One deleted elsewhere goes only when it holds nothing. A branch stays while it has commits nothing else has.
- Nothing removes a worktree while another chat works in it. What becomes of a finished chat's is below.
- Refuse what cannot fit on the disk before anything is made: three runs of a 33 GB project once filled C:.
- Windows name a worktree by its id, never by a path, and only the computer that made it changes it.

**A new chat in a worktree shows as it is sent,** like any other (the owner's words): no state, line or word for the worktree.

- Its folder and `worktree` stand for good from the first moment. A passing state of its own was built first and given up after two reviews with 38 faults.
- The reply that finds no worktree has it made before its CLI starts, once, however many wait for it. A failure is that reply's error, and Retry makes it anew.
- Whatever makes, makes again or removes a worktree goes in a turn (`making.rs`): take it before the first await, and look at the record and the folder anew once it comes. Without that a second move lost the first worktree, and a message was answered in a folder that went.
- Anything new that reads a chat's folder waits for `making::ready` first.
- **Refuse or keep, rather than wait or defer:** each mend here that waited brought new faults, those that refused or kept ended them.
- Read `projectLocation` for what is about the project, and `location` for what runs.

**Worktrees by turns, and the clean-up,** in 2.0. The owner picked each of these.

- Reuse is off until it is turned on for a project. An open chat keeps its worktree. No chat waits for one: where none is free a new one is made, after one more look of about a second where something is at each. The one unused longest is taken first. Free ones go after 3 days, and sooner while their disk has less than 50 GB free.
- None is taken or removed while a chat or a program works in it, while it holds a file nobody committed, or while its user means something with it (`Slot::is_meant`). What is in doubt stays: `chats::work` alone says what is somebody's work, `Pool::nobodys` whose a free one is, a list or a record that cannot be read makes nobody deleted and none free, a chat whose file is gone for now counts as open, and a worktree whose whole disk is away is not gone (`is_gone`). Where a chat works is looked up as something is taken or removed, links included, and noted for one whose file goes missing (`guests.rs`): one nobody looked at may work in any.
- Whose checkout stands somewhere is told by the app's own mark in the folder git keeps of it (`marks.rs`): git gives that folder's name out again. Whatever takes or deletes one settles that in one moment with whoever came meanwhile (`Pool::settles`).
- **Nothing of one is given up before it lies aside,** where nobody comes to it, and was seen there to hold just what its user was told, file by file (`chats::steps_out`, `seen.rs`). A yes covers what the very question told, by its mark (`Told`, `Held::mark`), which the removal brings back, and nothing that came since: a deletion stops the replies, looks once more and asks again. Each exception to that was a hole.
- Never look into a submodule to let its worktree go by itself: each such check missed something (`submodules.rs`).
- Ask git about one that may go with `seen::LOOKING`: no watcher of its own answers then (`watchers.rs`), and no hook writes there. And ask `index.rs` what git keeps quiet about: links it goes through, files it takes for unchanged or was told to pass over.
- **No step goes through a link in a worktree.** One in the place of a folder led a removal into another repository, whose `.git` it deleted. No link leads the next chat out of its worktree either (`own_files::keeps_within`).
- Nothing goes by itself before the user agreed to a first clean-up, unless the project reuses. A clean-up takes only what its dialog named, Remove only what it told of, and a deletion that had to wait only what lay there then (`Record.lost`).
- A chat's folder is its own for good (`Record.root`) and leads to the worktree it has (`Record.at`), which is another chat's tomorrow. Never save, sync or show `at` as a chat's folder. What goes through a CLI's pipe goes through `Names`, what is read from a CLI's own records through `Worked`, and a path Windows opens in a distribution through `folders::reached`.
- The chats' records alone say who has which, written before git touches anything, so that an app which ended goes on from there. Test a new step by ending there. What git half did looks like what somebody wrote since, so going on gives nothing up.
- What git ignores stays with its chat, but for what a build provably made: a tool's own folder (`own_files::TOOLS`), one with a cache's tag or what a tool finds it by (`WITHIN`), or one beside what it is built from (`BUILDS`). A name alone proves nothing: `out` held reports. In the folder a finished chat kept, every file counts as somebody's but those git ignores by the rules of its last commit and of this computer, never by one that lies there (`seen::others`): each list the app took of its own files made somebody's one of them, and git's own list leaves some out.
- What a CLI says of a file's own content stays as it is (`names::EDITS`, `CONTENT`): an Undo looks for just that.

**The branch last chosen** for a new chat in a folder is where the next one begins, with Worktree on or off (the owner's words). Without a worktree that holds only while the folder is where it was as the branch was chosen, so that no chat takes it from where somebody has put it since. The rule stands twice: `askedBranch`, `asLastBranch` in `chat-worktrees.ts` and `asked`, `as_last` in `native/src/worktrees/repository.rs`.

**Comparisons** send one task as several runs, each an ordinary chat.

- No judge and no scores, at most the owner's pick (the owner's words).
- Runs in a project start from one snapshot of the folder, made through an index of its own: the user's index, stash, branches and files stay untouched. Apply puts a run's changes into the folder whole or not at all.
- The lists, the badge and alerts treat a comparison as one. Move to history and deletion take every run, and deletion their worktrees and branches by force.

After a change to any of this run `node scripts/native-worktree-smoke.mjs`, a real Claude over a checkout that takes git seconds, and `node scripts/native-reused-worktrees-smoke.mjs`, where it has worktrees by turns. In 1.x's window it is `scripts/chat-worktrees-native-smoke.mjs`, for comparisons `scripts/comparisons-native-smoke.mjs`.
