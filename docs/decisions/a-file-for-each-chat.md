# Each chat is a file of its own, and a window holds it without its work

Holds since 7 December 2026, on the computer and on the relay. The owner asked that a save write only what changed; how was an agent's choice.

**What was decided.** `workspace.json` lists the chats and holds everything else. Each chat lies in a file of its own beside it, as the JSON it was
saved as. So does the copy the sync compares with, and each chat on the relay, but that since January 2027 these [name the work of their
replies](work-goes-over-once.md) instead of holding it. A window reads the chats "light", without the calls, thoughts and changed files their replies
recorded, and fetches the work of one as it is opened or as a reply runs in it.

**While a reply runs, only what is new in it is written,** since 1 January 2027, to which the owner said yes the same day. Each save adds a line to the
end of a file beside the chat's, in `chat-additions/`, which says what changed in the reply since the one before. The chat itself is written again as
the reply ends. Whoever reads it meanwhile gets both as one.

**Why.** One file had held everything. With 1,154 chats it was 914 MB, and saving six that had changed wrote all of it: 340 to 390 GB in an hour. The
relay did the same for each upload and answered nobody for 8 to 10 seconds, so that computers counted as offline. And 851 of the 878 MB a window held
were the work of replies, in chats of History that nobody had open.

With a file for each chat a running reply still wrote its whole chat every few seconds, also where only the time of its command had moved on. Eight
chats of up to 23 MB wrote 1,027 MB in four minutes, for 0.07 MB that were new, and the app 668 GB in 33 hours. An SSD of a terabyte is made for 600 TB.

**What else was tried.** Reading and sending the one file in parts (November). It ended the crashes, since a page holds 4 GB at most and a single text
512 MB. It still wrote as much as before. To keep the chats here as the relay does, which [names the work of their
replies](work-goes-over-once.md), was left: a 1.x could not read them, and [there is a way back from
2.0](../promises/updates.md#the-app-the-desktop).

**What follows.**

- Nothing is left out for it: a chat of any size is kept whole.
- **A save cut short loses nothing.** On the computer it has changed nothing: new files first, then the list in one step, and only then the old files
  go. On the relay a chat's file is replaced and the list follows, so what came through before the cut stands, and a new chat the list does not have
  yet is sent again.
- **A chat is read through `chat_files.rs` alone,** which puts the two files together, and one save of it is told from the next by what that calls it:
  the name of its file with how much was added to it. The file's own name stays the same while a reply runs.
- **As the app ends every chat is whole,** also one that work of an ended reply was still added to. So whoever goes back to a version from before finds
  all there is. Only after a crash in the middle of a reply that version lacks what the reply came to last, unless the app was opened once more.
- How a reply stands is never in what was added: who ends the replies that nobody runs goes by the chat's own file, and on 2.0 the server's updater.
- Once the additions come to a quarter of the chat, and to a megabyte at least, it is written whole: each save reads them all, and so does whoever reads
  the chat.
- Nothing is added behind a line that a crash cut short or that is damaged, since nobody would read it: the chat is written whole then. A line that is
  no JSON any more stays beside it with all that follows, as `.damaged`.
- Every other change of a chat writes it whole.
- What a reply streams is saved only as fast as half a megabyte of its chat a second allows, and every 15 seconds at the latest, since the sync reads
  the chat after each save. Its end, a plan, a question and a changed file are saved at once.
- Whoever needs the work of a chat that nobody has open reads that chat whole first. Taking a light one for a chat without work would lose it.
- Releases up to 1.5.0 refuse such a list and leave it as it is.
