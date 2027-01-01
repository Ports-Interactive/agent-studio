# A beta is a release like any other, on a channel of its own

Holds since 7 December 2026, and for 2.0 since 24 December 2026.

**What was decided.** Each device follows Stable or Beta. A beta is a whole release with its own plain number, which GitHub marks as a pre-release, so
that its latest release never is one. Pushed on to `main` as it is, the same beta becomes the stable release: nothing is built again. 2.0 comes out as
betas while 1.x stays the stable release.

**Why.** The owner: "have a "beta branch" on the auto-update releases so I can make new versions and test it before publishing to everyone on a
"stable branch"". And for 2.0: "Could we technically launch 2.0 on a beta branch, while still launching stable release on the 1.x app?"

**What else there was, and what spoke against it.**

- *Numbers such as 1.6.0-beta.1.* Windows' `.msi` takes only three plain numbers. So the stable releases skip those of the betas between them, which
  the owner took: "I don't think it's a big deal for stable to jump from for example 1.5.6 to 1.6.10".
- *Building the stable release anew.* It would be another package than the one that was tried. So `main` has to hold the very files of the beta.
- *2.0 as an app of its own beside 1.x.* The previews before the first beta were that. A beta takes the place of the app instead, with its chats and
  settings, and 1.x's installer brings the old one back.

**What follows.**

- The Beta channel is 2.0's from its first beta on: a 1.x has a lower number, and nothing ever goes back by itself.
- 2.0 has packages for Windows and macOS, and none for Linux yet. A stable release reaches every copy, so 2.0 publishes nothing on `main` until it has
  them all.
- A copy on Beta that the newest beta has nothing for goes on with the stable releases, or it would get none at all.
- The Mac's package joins a beta that is out (30 December 2026). GitHub's Macs took 18 to 71 minutes for each half of it, where Windows took half an
  hour for all, and many times that day there was none within a quarter of an hour. Nobody else is to wait for that. A stable release has to hold all
  of them as it comes out, since the copies on Stable have no other to go on with.
- One fixed pre-release, `beta-channel`, tells the copies which release is newest. It is the only thing published that is ever replaced, but for a
  beta's own list of its packages as the Mac's joins it.
