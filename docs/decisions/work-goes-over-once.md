# What a reply did goes over once, and its chat names it

Holds since 1 January 2027, for the relay and for whatever syncs with it. The owner had been told that one chat of 268 MB went to the relay whole with
every change, and wanted it looked into. How it was mended was an agent's choice, to which they said yes the same day.

**What was decided.** The relay keeps what replies recorded as they worked, their edits and the pages they showed as pieces, each once, under the
SHA-256 of what it holds, as it does with images. A chat names them where they belong. So a change in a chat sends what changed and the words of its
messages, and nothing that the relay has. A computer's own files hold its chats whole, as before.

**Why.** 260 of the 268 MB were thirteen pages that Codex had shown, each with its pictures inside. But every chat paid in the same way. With six at
work, of 1 to 5 MB each, a computer sent 1.2 MB a second for hours. The phone loaded the chat it showed anew with each step of its reply. And the
relay had all chats of 2.6 GB in its memory.

| Over the owner's 2,984 chats | Before | Since |
| --- | --- | --- |
| One change in the chat of 268 MB sends | 268 MB | 0.14 MB |
| One in a chat of 4.2 MB | 4.2 MB | 0.12 MB |
| The relay answers nobody else meanwhile | 2 s, 0.06 s | 0.03 s, 0.02 s |
| The relay's memory, and how long it takes to start | 5 GB, 24 s | 0.4 GB, 3 s |
| The copy a computer's sync compares with | 2.6 GB | 83 MB |
| What the sync does as the app starts | reads both copies of every chat | 30 ms |

**What else there was.**

- *Taking only the pages out,* as the images are, would have mended that one chat. The work of the replies is four fifths of all.
- *Sending the difference between two copies* needs both sides to hold the very same one, and the relay would still have kept, checked and saved each
  chat whole.
- *Keeping a computer's own chats so as well* would spare its disk too. But a 1.x could not read them, and [there is a way back from
  2.0](../promises/updates.md#the-app-the-desktop). Its disk is spared [in another way](a-file-for-each-chat.md): a running reply adds what is new in it
  beside its chat.

**What follows.**

- **The same data has to have the same names.** Otherwise two computers send each other a chat for ever. So a message is cut as the copy beside it
  was, whoever cut that one and by whichever rule, and only what is new goes by the rule: runs of some 64 KB, and the open end of a running reply
  stays in its message. Nothing is ever put into the middle of a reply's record, so the pieces before a change stand.
- A merge looks only into messages that two sides have otherwise, and those it reads whole first. Of every other the names say that it is the same.
- An app from before that gets its chats whole and sends them whole, and the relay cuts them. So it does with what it had itself, in the minutes after
  its first start, while it answers.
- The relay lets a piece go once no chat has named it for an hour or two.
- **A chat of which a part is lost is never passed off as whole.** The relay checks each piece as it reads it, so one that its disk damaged counts as
  lost. An app then waits with that one chat and says so, the phone shows what was said in it, and an export names it. Apps up to 2.0.5 take a chat
  that is left out for the copy they have, and send that over what others wrote since. So they are told that it is yet to come, or why it is not
  where nothing else comes, and what changed on them can wait until then. Any computer that has all of the chat brings the piece back with its next
  change of it.
- What the sync compares with is no second copy of the chats any more. A chat whose file is gone on a computer comes back from the relay. An older file of
  it that a program had held stands in only where the sync had nothing later: it would pass for a change made there, and undo on every device what
  came since.
- An older version of the app takes that copy for none and compares everything once more.
- **A relay from before cannot read what this one saved,** and does not start over it. The way back is the backup that the updater makes before it puts a
  release in ([the server](../standards/vps.md)).
