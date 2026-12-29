# A chat goes on in its CLI's own session, not from its text

Holds since September 2026, for Gemini since December.

**What was decided.** Each chat has one session of its CLI, found by a note the app keeps on that computer. A reply resumes it and gets only the new
message. The saved chat is what one reads, and no longer what the agent is told.

**Why.** Before, every reply got the text of the chat again. What the agent had read, run and thought was gone with each reply, since the chat shows
only what it said. In a trial the agent read facts from a file that was then removed: resumed, it knew them; given the text of the chat, it did not.

**What follows, and could be asked again.**

- **Another account gets a copy of the session,** and the first keeps its own. Starting there from the text would lose the same things. Only accounts
  that share one folder go on in the very same session.
- **A session that is gone is replaced, one that is damaged is refused.** Claude Code deletes sessions after 30 days, which is nobody's fault, so the
  chat goes on from its text and says so. With a damaged one the message is refused: going on from the text would hide how much the agent had lost.
- **Claude's own period is made ten years,** also in the settings that its terminal shares, where they name none. Without that line, whichever Claude
  program starts first in a day deletes the sessions of the app's chats. A period of the user's is left alone.
- **Sessions never leave their computer,** not by the sync either, so a chat can't move to another computer.
- **A session is known by a fingerprint of all it received,** so a history that was changed on another device is noticed before the agent is told two
  different stories. Both windows have to write that fingerprint alike: 2.0.0 did not, and refused every chat of 1.x.

**What it does not promise.** The same answers as in Claude's or Codex's own app: the app adds guidance and tools of its own, and theirs are missing
here.
