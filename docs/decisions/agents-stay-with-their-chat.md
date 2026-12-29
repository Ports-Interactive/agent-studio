# An agent stays with its chat until its user closes it

Holds since 28 September 2026.

**What was decided.** A Claude or Codex CLI is not ended with its reply. It waits for the next message, with no limit on how long or on how many of
them there are. Archiving or deleting the chat ends it, and quitting the app.

**Why.** What an agent left running lives in its CLI: a Monitor on a pull request, a server for the user to try. Ending the CLI ends them, and nobody
had asked for that. The next reply also finds its MCP servers still connected, and a Claude chat does not take a changed `CLAUDE.md` in again in full,
which once drove a chat of 834,000 tokens over its limit.

**What was there before.** Until 19 September each reply ended its CLI. For nine days after that the four chats used last kept theirs for fifteen
minutes, to save memory, so a fifth chat ended the first one's Monitor without a word.

**What it costs.** Memory, for each chat that is open. The app's answer is to show it, in the meters and in Resources, and to leave closing to the
user.

**What still ends one.** A reply that failed, since nobody knows then how the CLI stands; a rewind or an Undo of edits, which change what it knows;
and what a CLI reads only as it starts: another account, a reasoning level, Plan or Build, for Codex the model, for Claude Fast and a JSON shape, the
size to compact at, the instructions for every chat, a CLI that was updated. `pool::fingerprint` has all of it.

Claude's model and how much it may think go in as it runs, so those end none. A limit of usage doesn't either: the CLI is well, and only that one
request was refused.

**Archiving counts only where a person did it.** Each start of a desktop moves its open chats to History and the sync carries that around, so what
comes by the sync ends nothing, but for a deletion.
