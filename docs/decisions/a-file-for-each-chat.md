# Each chat is a file of its own, and a window holds it without its work

Holds since 7 December 2026, on the computer and on the relay. The owner asked that a save write only what changed; how was an agent's choice.

**What was decided.** `workspace.json` lists the chats and holds everything else. Each chat lies in a file of its own beside it, as the JSON it was
saved as. So does the copy the sync compares with, and each chat on the relay, but that since January 2027 these [name the work of their
replies](work-goes-over-once.md) instead of holding it. A window reads the chats "light", without the calls, thoughts and changed files their replies
recorded, and fetches the work of one as it is opened or as a reply runs in it.

**Why.** One file had held everything. With 1,154 chats it was 914 MB, and saving six that had changed wrote all of it: 340 to 390 GB in an hour. The
relay did the same for each upload and answered nobody for 8 to 10 seconds, so that computers counted as offline. And 851 of the 878 MB a window held
were the work of replies, in chats of History that nobody had open.

**What else was tried.** Reading and sending the one file in parts (November). It ended the crashes, since a page holds 4 GB at most and a single text
512 MB. It still wrote as much as before.

**What follows.**

- Nothing is left out for it: a chat of any size is kept whole.
- **A save cut short loses nothing.** On the computer it has changed nothing: new files first, then the list in one step, and only then the old files
  go. On the relay a chat's file is replaced and the list follows, so what came through before the cut stands, and a new chat the list does not have
  yet is sent again.
- A computer still writes a chat whole. So what a reply streams is saved again only as fast as half a megabyte a second allows, and every 15 seconds at
  the latest, while its end, a plan, a question and a changed file are saved at once.
- Whoever needs the work of a chat that nobody has open reads that chat whole first. Taking a light one for a chat without work would lose it.
- Releases up to 1.5.0 refuse such a list and leave it as it is.
