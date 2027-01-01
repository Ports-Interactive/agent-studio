# The server fetches its releases, and tries each on a copy first

Holds since 23 September 2026, the trial since 20 November, the betas since 24 December, the wait without a limit since 31 December.

**What was decided.** The server looks for a new release every five minutes and installs it by itself. It takes only one signed with the app's key,
builds and tests it as a user who sees none of the chats, starts it on a copy of them, and only then stops the relay that runs. It fails a release on
evidence alone: a process that ended, or one that neither answers nor does anything. No length of time ends one that works.

**Why.** The way in is the signature, so nothing outside holds a key to the server, GitHub neither. The rest was learned:

- The relay had thirty seconds to answer. On a slow day in November two good releases needed longer, and were taken back while they were starting.
- When that came to light, the version that ran could no longer read its own chats, which had outgrown it. Going back would have left the server
  without a relay. So the new one shows first that it reads them, and gets a second start where the old one no longer comes up.
- A limit of two hours on the whole work once ended an update in the middle of it. Each step is now written down before it is taken and can be done
  again, and only a run that stands still is ended.

**What else there was.**

- *Putting each version there by hand,* as in the first two weeks.
- *An updater that updates itself.* Code of a release would then run as root. It stays as it is until somebody installs a new one.
- *Packing the backup while the relay stands still.* It took 24 seconds where writing it takes 3, with every device cut off. It is packed afterwards.
- *Two hours for the app that runs chats there, as for the relay.* A reply goes on while the relay restarts, and ends with that app: what ran for
  longer was cut off.
- *Waiting for every reply the relay has as running,* as the relay does. On 31 December 2026 those were 20, one of them on the server. With no limit the
  owner's own computer, where some nearly always run, would have kept that app from every release.

**The owner's part.** The server follows the betas at their word: "I would like to start using the 2.0 on my mobile (viewer), the relay/server is used
only by me anyways". What the phone shows is therefore always the newest beta's page. The way it installs them is an agent's.

On 31 December 2026 a reply on the server was about to be cut off after two hours. An agent asked: "I'd have the server wait until none of its own
replies run, with no time limit. The downside is that the program that runs chats there may get an update later. The relay and your phone's page would
still update as they do now. Shall I change it that way?" They said: "Yes".
