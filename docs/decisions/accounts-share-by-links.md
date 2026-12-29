# A second account is a folder of links into the first

Holds since October 2026 for Claude, and since December 2026 for Codex on the same computer.

**What was decided.** An account added in the app has a folder of its own with its login in it. What is shared of that folder (settings, instructions,
rules, skills, and for Claude memories, past chats and plugins) is a link into the CLI's own folder, `~/.claude` or `~/.codex`.

**Why.** The owner wanted Agent Studio and the Claude app to be interchangeable: what is configured or remembered in one is there in the other, and is
kept up in both. With links the CLI itself reads and writes the one file, and nothing has to be carried back and forth.

**What was there before.** The app told each account as it began where the instructions, memories, skills and servers were. Settings, plugins and past
chats stayed apart. This way still serves Codex in WSL, and an account that shares with another account and not with the computer.

**What else was tried for the links on Windows.**

- *Hard links* need no permission, and broke at the first save: Claude Code writes a new file and puts it in the place of the old.
- *Real links for everything* need Windows' Developer Mode. The owner asked for one question by Windows in its place.
- So folders are junctions, which anyone may make. The few files are real links, for which Windows asks once for all accounts, and again for one that
  is added later, and a small helper of the app makes them. The app itself never runs with more rights than its user.

**Why Codex shares less.** Its chats and memories are listed in databases beside them, and SQLite names a database's journal after the path it was
opened by. Through a link the account and the terminal would write two journals for one database. So chats, databases and memories stay the account's
own, and its chats don't show in the Codex app.

**What follows.** A profile's folder must never be deleted as it stands: whoever follows its links deletes the user's own files. What an account had
before it shared is moved over, never on top of anything, and what differs is kept beside it.
