# Updates

What whoever uses the app can count on as the app, the agents' CLIs and the server get new versions. A change that breaks a line here is a fault,
unless the owner asked for it. **1.x**, **2.0**, **the desktop** (both windows), **the phone** and **the server** say where a line holds.

## The app (the desktop)

- **An update interrupts nobody.** The app looks for one half a minute after it starts and every six hours, loads it beside the work, and then waits.
  Nothing is installed until its user presses Restart to update, or quits while no reply runs.
- While a reply or a screen's job runs on this computer, Restart is closed and says what it waits for. Whoever quits then installs nothing, and the
  next start loads the update again.
- What a chat left running in the background, such as a server or a Monitor, ends with the restart, as with every quit.
- Before the restart all that was written and changed is saved, drafts too. If the chats can't be saved, the app says why and does not restart.
- After Restart the app opens again. After a quit it stays closed. Closing the window into the tray installs nothing.
- **On Windows the installer waits for the app to end,** also on a computer that takes its time for that. Whoever opened the app again meanwhile is asked
  before it closes.
- **Chats, accounts, sign-ins and settings stay as they were,** from version to version and from 1.x to 2.0. Only from a 1.x older than 1.5.10 the
  look, the sizes and the widths of this device begin anew in 2.0.
- **There is a way back from 2.0.** Choose Stable, then run the installer of the newest 1.x over it: it opens on the same chats. Left on Beta, it
  would update itself to 2.0 again. If 2.0 crashed in the middle of a reply, open it once more first, or 1.x lacks the end of that reply.
- Before the restart its user can read what the update brings.
- A check that failed says why, and the app tries again after an hour. Checking by hand works too, until an update waits: then a newer one is looked
  for only after the restart.

## Stable and Beta (the desktop)

- Each device chooses for itself, and is on Stable until somebody chooses Beta there. The choice is never sent to another device.
- Stable never installs a beta. Beta installs whatever is newest, a beta or a stable release.
- **No version ever goes back by itself.** Who leaves Beta keeps their version, and is told so, until a newer stable one is out.
- Changing the channel looks at once and drops what the other one had found or loaded, so that it is never installed.
- A copy on Beta goes on with the stable releases as long as the newest beta has no package for its system.

## What is let in (the desktop and the server)

- **Only a package that was signed with the app's own key, for the very version it is offered as.** Any other is thrown away, and the app says so.
- Looking for updates sends nothing of the user's: the app asks GitHub for the newest release, and the npm registry for the newest Codex, with no
  account and no key. Claude's and Google's own updaters ask their makers.
- A copy that can't replace itself says so: a development build, a program that was never installed, and a `.deb` or `.rpm` package of 1.x, which
  names the AppImage instead. The Windows installers, the macOS app and the AppImage of 1.x update themselves.
- Windows asks for an administrator only where the app was installed from the `.msi`, which is for everybody on the computer.
- The installers carry no certificate of Microsoft's or Apple's, so Windows warns at the first install by hand. An update brings no such warning.

## Which version runs

- Settings → About has the version that runs and what every release changed, with the running one open. The updates of the app stand there in **2.0**,
  and under App updates in **1.x**.
- **The phone** has nothing to update, since its page comes from the server. Its About names the version of the page it shows, so an old page that
  stayed on the phone can be told.

## The agents' CLIs (the desktop and the server)

- **Claude Code, Codex and Antigravity CLI are kept current by the app,** since they do not do it themselves as the app runs them, and an old one
  lacks the newest models. The app has each run its own updater, and never loads a CLI from anywhere itself.
- Each can be turned off, for this device alone, and Claude Code's own switch against updates counts here too. Looking for updates by hand updates
  them all the same.
- What the CLI's own release channel, its version policy or an administrator holds back stays as it is, and the app says why.
- **No reply is cut off for it.** A chat goes on in its session, with the new version from its next reply on. In WSL that is once the app has let go
  of the process it keeps for the chat.
- On Windows a Codex that npm or another package manager installed can't be replaced while it runs. It waits until no reply runs here and no chat
  keeps a Codex ready, and Settings says that it waits.
- The models to pick from are read anew after an update.
- Settings has the version of every installation and what its last check came to: current, updated from which version, waiting, owned by a package
  manager (with the command that updates it), or failed, in the CLI's own words.
- In WSL only a distribution that runs already is looked at, and an update never starts one. A Gemini CLI there updates itself.
- Antigravity's own updater opened a console window every time it ran, so it is off in all that the app starts. In a terminal it goes on as ever.

## The server

- **It installs each new release by itself,** within minutes: the relay, the page the phones open, the app that runs chats there, and the Windows
  installer it offers for download.
- A new version is tried on a copy of the chats before the old one is touched, and the chats are backed up. If the new one doesn't serve, the old one
  runs again on the chats as they were.
- **No reply ends for an update.** The relay waits for those that run, two hours at most, and is then away for about a minute. They go on meanwhile and
  show as running on every device.
- The app that runs chats on the server waits until no reply runs there, however long that takes. So it can be older than the relay and the phone's
  page for a while. What else its chats left running there ends as it restarts: a server, a Monitor, a command of a workflow.
- Every device stays signed in through an update.
- It follows the stable releases unless told to follow the betas, and goes back to an older version only when told to.
