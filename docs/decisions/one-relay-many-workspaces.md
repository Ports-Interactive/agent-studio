# One relay for several people, and one who administers it

Holds since September 2026.

**What was decided.** A relay can hold a workspace for each of several people, each with a key and nothing else in common. Exactly one of them
administers the others: it makes, names and closes them and gives out new keys. Handing that over takes it from the one who had it, in the same step.

**Workspaces, and not users with rights.** A key opens one workspace and all of it. Nothing asks who somebody is or what they may do inside. Several
devices with the same key are one person's. The first workspace is the owner's, with the key the server was set up with, and what was there before
stayed as it was.

**Why exactly one.** At first several workspaces could administer, and only the last one could not be removed. A day later it became one that is
handed on. Whoever administers can make a new key for any workspace and so open it: that is a trust to give once, and to know who has it.

**What it doesn't do, and says so.**

- Chats are not encrypted against whoever runs the server. They can read its files.
- There are no rights for single devices, no shares of the computer's time, and no accounts of agents that several people use.
- The server as a computer ([the-server-is-a-computer.md](the-server-is-a-computer.md)) belongs to the first workspace. Others bring their own
  computers.

**What follows.** What somebody may see is worked out from their key or session and never from an id they send. A workspace that is closed keeps its
chats, since closing is about access and not about data. A computer stays with the first workspace it joined, so that nobody's chats end up with
another person by a mistyped key: a second person on one computer takes a Windows user of their own.
