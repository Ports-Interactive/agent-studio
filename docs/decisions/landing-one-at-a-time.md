# Chats land one at a time, with their checks done before

Holds since November 2026.

**What was decided.** A chat takes the turn of its repository only after all checks passed on its branch, merged with a fresh main branch. Under the
turn it fetches again, merges what came, runs what that can affect, and pushes. The turn outlives its reply by five minutes, and goes on to the next
after 20 minutes in which its work stands still. A repository that has a merge train lands the waiting branches together.

**Why.** An agent proposed the turn on 24 November 2026, since a chat did its long last checks again whenever another landed first. The owner had it
built a day later, with all checks under it. Its three rules came on 26 November, after what happened then:

- Five chats waited 77 to 172 minutes in line, since each holder ran all its checks under the turn. Each push then sent the next one to begin again.
- A build hung for 94 minutes on a full page file, while its chat held the turn and four others waited.
- A message of the owner's ended a reply that waited for its build. Its chat lost the turn, and its place in line with it.

The train came a day later: even with short turns every push moved the main branch under the next chat.

**What else there was.**

- **A lock in the project's own scripts.** Each call of an agent is a program of its own, and a lock file that a dead chat left stays for good. A
  limit in one project's build script does not see the builds of the others.
- **Holding the landing during a measurement like any other work.** A commit and a push of seconds waited 16 minutes, main moved on, and all the
  checks ran again. So the steps of Git that land run for whoever holds the turn.
- **A turn that ends with its reply,** and one that lasts until it is given back: the first punished a message, the second a build that hung.
