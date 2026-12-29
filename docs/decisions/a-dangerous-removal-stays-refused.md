# A removal that Claude Code holds to be dangerous stays refused

Holds since November 2026.

**What was decided.** Chats run with permissions bypassed, and Claude Code still wants a person's word for some removals: `rm` or `rmdir` on a
variable that may be empty (`$D/*.png`), on the whole working folder, on a folder at the top of a disk. Agent Studio refuses them at once. The agent
hears it in the words Claude Code uses in Claude's desktop app: a safety check refused it and not the user, it did not run, how it can be written
safely, no other way around it, and otherwise the removal is left to the user. There is no button to allow it, and nothing is allowed by itself.

**Why.** The owner asked what Claude's own places do and said: "Keep it aligned with the claude code desktop then". The check guards against wiping a
folder, and an agent mostly writes the command safely at its next try, as real ones did when it was tried.

**What else there was.**

- *A question to the user,* as in the terminal, where it stands for two minutes. In a chat nobody may be looking.
- *Allowing it,* since chats have full access. Then the one check that is left would be worth nothing.
- *The same refusal for every tool, with a word about planning.* It was so until then. An agent believed that its session was in Plan mode, stopped,
  and asked its user to turn that off. Planning is named only while Claude Code says that it plans.
- *Claude Code's own refusal for its desktop app.* It keeps that for its own programs, so the app says the same words itself. One difference is left:
  a `PermissionRequest` hook of the user that would allow the call comes too late. Claude Code's switch against the check,
  `CLAUDE_CODE_EVEN_MORE_DANGEROUSLY_SKIP_PERMISSIONS`, changed nothing when tried with 2.1.317.
