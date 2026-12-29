# The server is a computer like any other

Holds since October 2026.

**What was decided.** The server the relay lives on also runs the app, without a window, and stands among the computers. Chats are started on it from
the desktop or the phone, run with its files and tools, and go on while every other computer is off. The owner: "allow the VPS to also be considered
as a host? So I can start chats and do things on the VPS/Server where the relay lives".

**What the owner chose with it.**

- **A user of its own on the server, who may also act as root.** Agents there can administer the whole server. That is the point of it, and the risk:
  whoever has the key of that workspace has the server.
- **Signing in from any device.** Nobody sits at a server, so its accounts sign in from the device at hand: the page opens there, Codex gives a code
  to enter on it, and Claude's page ends with a code to paste. The same way then came to every computer.
- **It is set up and updated together with the relay,** by itself.

**What it is not.** The relay itself runs no agent and knows no login: the app beside it does, paired with it as any computer is. And no login is
copied there from a desktop ([no-claude-login-is-copied.md](no-claude-login-is-copied.md)): each account signs in there once.

**What follows.**

- At first it was the desktop app with its page on a screen nobody saw, which took some 750 MB at rest. Since December 2026 it is the core alone
  ([one-core.md](one-core.md)).
- What makes sense only where somebody sits doesn't happen there: it puts no chats into History when it starts, alerts nobody, and never counts a chat
  as seen. As it starts again it speaks for its own replies only.
- It pairs with the relay's first key, so it belongs to that workspace alone ([one-relay-many-workspaces.md](one-relay-many-workspaces.md)).
