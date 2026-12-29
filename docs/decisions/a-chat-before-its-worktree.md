# A new chat shows before its worktree is there

Holds in 2.0 and on the phone since 28 December 2026. 1.x keeps the message in the box until the worktree is made.

**What was decided.** A chat that is to work in a worktree of its own shows as it is sent, as any other. It has the folder of that worktree from the
first moment and for good. The first reply that finds nothing there has it made, before its agent starts.

**Why.** The owner: "When creating a worktree or a chat, can it be immediate, so it feels more responsive? (you can still create the worktree in the
background, and just show it as loading (doesn't even need to show a special status, it should be similar to the booting up a new session))". Until
then the message stayed in the box for as long as git took: seconds for a few thousand files, minutes for many GB.

**What was tried first.** The window held the chat itself until its computer said where it works. Such a chat shows, but is neither saved nor synced
and has no folder yet, and it met everything else that a chat can do meanwhile: its drafts, its queue, Stop, Retry, a fork, a restart. Two reviews
found 38 faults, nearly all of them there.

**What follows.**

- The window has to know where the worktree goes before that is made, so its computer says so with the folder's branches, and both work out the name
  from the message and the chat's id.
- One thing at a time goes on with a worktree: making it, making it again, removing it. Whoever comes next finds it as the one before left it, whether
  or not somebody still waits.
- **Refuse or keep, rather than wait or defer.** Each mend here that waited for something brought new faults. Those that refused, or kept what was
  there, ended them.
- Nothing says "worktree" while it is made. A failure is the reply's own error, and Retry makes it anew.
- A switch of the folder's branch still comes before its chat, since that may have to ask, and so does moving a chat that has begun into a worktree.
