# A beta is built, signed and published on the owner's computer

Holds since 31 December 2026, for the betas of 2.0. 1.x's releases are built by GitHub.

**What was decided.** The checks before a beta make its packages too, and `scripts/release/publish.ts` signs them and puts them on GitHub. Apps, the
phone and the server fetch them there as before. A push of the commit to `beta` alone still has GitHub build and publish it.

**Why.** 2.0.5 took GitHub 37 minutes after hours of checks, 30 of them for installers that this computer makes in 3 to 7 where little else runs. The
owner: "Is there a way in the future to skip the github build and build locally and update directly?"

**What else there was.**

- *An installer for this computer alone,* with no release. It is there already ([a package of your
  own](../standards/releases.md#a-trial-and-a-package-of-your-own)), but the phone and the server stay behind.
- *Building as it is published.* On a computer full of other chats' work that takes as long as GitHub does. Made during the checks the packages cost
  nobody a wait.
- *Sending out what the checks had tried.* Those carry a name and an identity of their own, or they would take the place of the owner's running app.

**What GitHub's computers gave, and what gives it now.**

- *A clean computer each time.* The Windows packages are built in a fresh copy of the commit with its own `npm ci`, without what the shell has set for
  other builds. Cargo keeps what it built of other people's packages, as it did on GitHub.
- *An old Linux.* A program needs the glibc it was built with, or a newer one. The server is built in an unpacked Ubuntu 22.04, as on GitHub, and
  needs the same 2.34.
- *Nobody's name.* A program carries the paths it was built from, which on GitHub were a runner's. Here they would name the owner's folder in a public
  download, so they are taken out, and a build that still has one fails.
- *A key that lies nowhere else.* It lay on this computer before. No build here is given it: the signing program gets it alone, once all is built. In
  GitHub's build, which stays as the way back, every package's build script could read it.

**What follows.**

- What is signed is just what the builds left, by the fingerprint each wrote down with its commit. A build that was cut off leaves none.
- The publishing script puts nothing out unless it is told to, and deletes nothing on GitHub: a draft or a tag there may be somebody else's. What was
  cut off goes on as it is run again.
- What a beta needs of a computer is on the owner's: Windows, WSL with bubblewrap, and `gh` signed in there. Another one has GitHub build it.
- A Mac's package can only be made on a Mac. GitHub builds and signs it from the push to `beta`, and adds it to the beta that is out by then ([why it
  comes later](betas-beside-stable.md)). The owner's MacBook would be quicker, but it is often shut, and has no key.
