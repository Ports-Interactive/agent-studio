---
paths:
  - "src/lib/{comparisons,chat-worktrees}.ts"
  - "src/lib/repositories.svelte.ts"
  - "src-tauri/core/src/worktrees.rs"
  - "src-tauri/core/src/worktrees/**"
  - "src-tauri/core/src/worktree-include.sh"
  - "native/src/{comparisons,worktrees}/**"
  - "native/src/chat/start.rs"
  - "native/src/settings/worktrees.rs"
  - "scripts/native-worktree-smoke.mjs"
  - "src/lib/components/{ComparisonView,ComparisonDialog,CompareRuns,ChatStart,WorktreeDialog,WorktreeSettings,SwitchBranchDialog}.svelte"
  - "docs/promises/worktrees.md"
---

# Comparisons, branches and worktrees

**Nothing of the user's is lost.**

- The app clears only what it made. It makes a folder itself before git fills it, a record is a chat's own only by its id, and what stands at the folder of a removed record counts as the app's only while the record says that it was being made. Anything else is somebody's: neither go on with it nor remove it.
- A failed start or switch leaves the folder as it was. A switch of the folder's branch asks first where uncommitted changes are in the way or chats work there.
- Deleting a chat removes its worktree, and its question names the uncommitted files and loose commits that go. One deleted elsewhere goes only when it holds nothing. A branch stays while it has commits nothing else has.
- Move to history never removes a worktree, and nothing does while another chat works in it.
- Refuse what cannot fit on the disk before anything is made: three runs of a 33 GB project once filled C:.
- Windows name a worktree by its id, never by a path, and only the computer that made it changes it.

**A new chat in a worktree shows as it is sent,** like any other (the owner's words): no state, line or word for the worktree.

- Its folder and `worktree` stand for good from the first moment. A passing state of its own was built first and given up after two reviews with 38 faults.
- The reply that finds no worktree has it made before its CLI starts, once, however many wait for it. A failure is that reply's error, and Retry makes it anew.
- Whatever makes, makes again or removes a worktree goes in a turn (`making.rs`): take it before the first await, and look at the record and the folder anew once it comes. Without that a second move lost the first worktree, and a message was answered in a folder that went.
- Anything new that reads a chat's folder waits for `making::ready` first.
- **Refuse or keep, rather than wait or defer:** each mend here that waited brought new faults, those that refused or kept ended them.
- Read `projectLocation` for what is about the project, and `location` for what runs.

**The branch last chosen** for a new chat in a folder is where the next one begins, with Worktree on or off (the owner's words). Without a worktree that holds only while the folder is where it was as the branch was chosen, so that no chat takes it from where somebody has put it since. The rule stands twice: `askedBranch`, `asLastBranch` in `chat-worktrees.ts` and `asked`, `as_last` in `native/src/worktrees/repository.rs`.

**Comparisons** send one task as several runs, each an ordinary chat.

- No judge and no scores, at most the owner's pick (the owner's words).
- Runs in a project start from one snapshot of the folder, made through an index of its own: the user's index, stash, branches and files stay untouched. Apply puts a run's changes into the folder whole or not at all.
- The lists, the badge and alerts treat a comparison as one. Move to history and deletion take every run, and deletion their worktrees and branches by force.

Run `node scripts/native-worktree-smoke.mjs`, a real Claude over a checkout that takes git seconds, after a change to any of this. In 1.x's window it is `scripts/chat-worktrees-native-smoke.mjs`, for comparisons `scripts/comparisons-native-smoke.mjs`.
