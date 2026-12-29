# A rewind and a fork go on in a copy of the session, cut at that reply

Holds since 5 November 2026.

**What was decided.** The next reply after a rewind, and the first of a fork, goes on in a copy of the CLI's session that ends where the last reply
that stays ended. The copy holds that reply's results, reasoning and compactions, and nothing of what was discarded. The first session stays whole,
and that is what Undo goes back to.

**Why.** The owner asked for it as Claude's desktop app does it. Until then a rewound chat began an empty session and got the text of the messages
that stayed: one step back cost the agent all it had read since the beginning.

**What else there was.**

- *Claude Code's own way back* (`--resume-session-at`). It refuses to go behind a compaction, as Claude's app does, and long chats have several. A
  copy of the record, cut at the right line, goes behind any number of them.
- *Codex's fork* takes the turn to end at, and is used. But the copy it makes for another account would carry what was discarded, so there the chat
  begins anew from its text.
- *Refusing where no session holds the reply* (an import, a very old reply). A rewind that fails helps nobody, so the reply goes on from the text and
  says what is missing.

**What follows.**

- **Rewind asks nothing** when it is pressed on a message, since pressing chose the message and Undo takes it back. Only `/rewind` asks which.
- **Files stay as they are,** and the agent is told so, in the words of Claude's app. Taking files back is Undo edits, which names them one by one and
  can't take back what a command did.
- The same words sent again after a rewind are a new try and no retry. The chat's text can't tell the two apart, so a send says that a rewind came
  first.
