# Everything is checked before a release, and only what changed before a push

Holds since 16 December 2026.

**What was decided.** A push to `development` or `2.0` runs the checks its change can affect. All of them run on the commit a release publishes,
before it goes out, on this computer. GitHub's own computers build, sign and publish 1.x's releases, and test nothing. A beta of 2.0 is
[built here as well](betas-are-built-here.md).

**Why.** Until then all of them ran before every push. A change of a colour took 1 hour and 23 minutes, most of it the whole suite on a computer full
of other chats' work. The owner: "run only the affected tests and run only the full tests before the publish/release".

**What else there was.**

- *The tests on GitHub as well,* as it was until September 2026. They repeated what had run here and took 18 minutes where the slowest package took
  11, so every release waited for them.

**What follows.**

- The checks before a release are the only time all of it is looked at together. A fault that only shows in another part than the one changed can be
  on the branch until then. So a release never goes out over a check that fails, and a change made while they run gets its own checks again.
- What only macOS or Linux builds is first seen as a release is built for them.
- A beta's own packages come out of the checks, so they were looked at as far as nobody has to install them: their signatures, their version, and that
  the server answers what the VPS asks it first. What an installer does is checked with others, which the same script makes under a name of their own.
- The server builds each release once more and runs its unit tests before it takes it, so a package that only works on the computer that made it
  doesn't get in there.
- Choosing what a change can affect is the agent's job, and where it can't tell it runs all:
  [development.md](../standards/development.md#checks-before-a-push).
