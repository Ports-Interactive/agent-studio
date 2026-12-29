# No Claude login is ever read, copied or lent

Holds since 6 October 2026.

**What was decided.** Agent Studio never reads, copies, keeps or renews a Claude credential. An account that is to run inside a WSL distribution signs
in there once, through Claude Code's own login. A Codex account doesn't have to: its login on Windows is lent to it.

**Why.** Anthropic's legal page for Claude Code says that developers may not collect, store or pass on Claude's credentials or session tokens. Codex
has a way made for this: its app-server takes a login that its host manages, asks the host for a fresh token when one runs out, and writes nothing
down. So the Codex on Windows stays the only one that renews it.

**What else was tried.**

1. *Every login stays where it was made* (1 October). An account of Windows then had to sign in again in WSL, for Codex too.
2. *Lending both* (2 October), after the owner asked for it to work as in the Claude app, which needs no sign-in inside WSL. Before a Claude CLI began
   there, the app wrote the Windows login's access token into its folder, and copied each new one after it. It worked. It went four days later for the
   reason above, and the owner chose one sign-in for each account.
3. *Codex's lending* came the same day and stayed.

**What follows.**

- What the app wants to know of a login it asks the CLI: whether it is signed in, as whom, and how much of its limits is used. Who it is stays in
  memory and is never saved or sent.
- Claude Code renews its login as any command begins. A quick one that ended before the new token came had used the old one up, and each morning the
  account was signed out. So questions that Claude Code answers from its own files are asked with every connection refused, and nothing ends a CLI
  while it renews, but in WSL, where that is still to be mended ([plan](../plan.md)). That is all the app can do for a login it may not touch.
- **Before you turn this round** for Claude, read that page of Anthropic's again. For any other agent the question is whether its CLI has a way for a
  host to lend a login, not whether its file can be read.
