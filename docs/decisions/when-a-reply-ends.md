# A reply ends when its agent has what it waits for

Holds since September 2026, for turns between replies since December.

**What was decided.** Claude Code ends its turn while tests it started still run, and begins another by itself once they are done. The app counts
these as one reply: it stays open for sub-agents, for Claude's own workflows and for each command that **the agent itself said it waits for**, by a
tool of the app's. What an agent does after a reply ended, for a Monitor or a message from another chat, is a reply of its own.

**Why.** The app told its user that a chat was done while its tests ran, and what the agent then found was nowhere to be seen.

**What else was looked at.**

- *Waiting while anything runs.* A server left for the user would keep a reply open for good. No count of running commands tells a test from a server,
  and Claude Code's own word for being busy leaves commands out. Only the agent knows.
- *Ending at the first turn that follows.* Tried until 25 November: a Monitor's event came first, and the turn that read the tests went unseen.
- *Leaving out what comes between replies.* So it was until December. In one chat an agent mended a review's finding, pushed it, answered the thread
  and ended its watch in five turns that nobody saw. The owner: "Show them as replies".

**What follows.**

- **A message need not wait for such work.** While the agent is idle, the reply to the next message takes over and goes on waiting for it. Only a
  message that needs the agent started anew has to wait, since that would end the work.
- **A chat with a Monitor at work has not finished** (the owner's words): it tells of its end once that is over.
- An agent that forgets to say what it waits for ends its reply early. The report then comes as a reply of its own: one alert too many, and nothing
  lost.
- Codex and Gemini begin no turn for such work, so their replies end with the turn. Only a Codex goal takes several, which are one reply.
