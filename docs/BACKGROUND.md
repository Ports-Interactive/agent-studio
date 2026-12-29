# Running in the background

Closing the Agent Studio window keeps the desktop app running in the system tray (the menu bar
on macOS), the way the Claude and Codex desktop apps do. The window only hides, so everything the
app does on this computer carries on:

- Replies that are running keep going and save as they finish, and queued messages still send.
- Desktop alerts and the chime still announce finished replies, questions and input requests.
  Clicking an alert shows the window at its chat.
- Paired phones and other computers can still start chats that run here: the app syncs, says that
  this computer is online and does what they ask by itself, without its window.
- Parked CLI processes stay ready for the next reply until you move their chat to History,
  delete it or quit, and app and CLI update checks continue.

## Getting back and quitting

- **Windows:** click the Agent Studio icon in the system tray, or right-click it and choose
  **Open Agent Studio**. Windows 11 puts new icons in the hidden-icons flyout (the arrow beside
  the tray); drag the icon onto the taskbar, or turn it on in **Settings → Personalization →
  Taskbar → Other system tray icons**, to keep it in view.
- **Linux:** the icon opens a menu with **Open Agent Studio**, **Reload window** and **Quit Agent
  Studio**; desktops report no clicks on the icon itself.
- **macOS:** the menu bar icon opens the same menu, and clicking the Dock icon shows the window.
- **Everywhere:** opening Agent Studio again (Start menu, taskbar, desktop shortcut) shows the
  running window instead of starting a second copy. Two copies would share one workspace file,
  drafts and parked processes, so a second launch hands over and exits.

**Quit Agent Studio** in the tray menu ends the app the way closing the window did before: it
stops replies running on this computer, whose chats can go on at the next start
([below](#after-a-restart)), releases parked CLI processes, and installs a downloaded update when no
reply runs, without reopening the app. Hiding the window never stops work or
installs an update; **Restart to update** in the sidebar still installs one at any time. macOS's
own **Quit** (⌘Q) in the app menu is unchanged. In 2.0 it does the same as Quit in the tray menu, and so
do **Quit** in the Dock's menu and logging out, for which macOS waits until the app has ended.

**Reload window** in the same menu builds the window again while replies keep running, for a
window that stopped drawing or answering (added 2026-12-09, after a frozen window could only be
quit, which stopped its replies). It shows the window too. On Windows **Ctrl+R** does the same
while the window is in front, also when the window takes no keys. Before the window goes, it saves
its drafts and unsaved changes if it still can, and the new window opens the chat that was open.
On Windows the window is built on a new WebView2 browser process; on macOS and Linux its page
loads again.

## Turning it off

**Settings → Background → Keep running in the system tray when the window closes** is on by
default. Turning it off removes the icon and makes closing the window quit again. The choice
belongs to this computer: it is saved as `tray.json` in the app's local data folder, never synced
or exported, and the Viewer has no such setting because a browser tab has no window of its own to
keep running.

Linux shows a tray icon only with an AppIndicator library (`libayatana-appindicator3` or
`libappindicator3`). The app checks for one before adding its icon, because the tray library would
otherwise end the app; without one, closing quits and Settings explains why. The `.deb`, `.rpm`
and AppImage packages bring the library along. GNOME shows AppIndicator icons only with an
extension, such as Ubuntu's AppIndicator support; without it, open Agent Studio again to show a
hidden window.

## Shut down when chats finish

The power button beside Connections and Settings at the foot of the sidebar turns this computer
off once its chats finish (requested 2026-11-03, to leave the computer working through the
night). Click it to turn the watch on; it stays pressed, and its hover says what it waits for,
such as Waiting for 2 chats and 1 workflow. Click it again to turn it off.

- **What it waits for:** everything this computer would still do by itself. Replies running here:
  the window's own, those another device or a workflow started here, and those still waiting for
  background work or for an answer to a question. Messages queued behind a running reply that this
  computer sends once it ends: those any device queued in a chat that runs here, and its own in a
  chat on a computer whose app predates shared queues. Chats a usage limit stopped that go on here
  by themselves once it resets, while their account can answer and only when the reset is at most
  five hours away (requested 2026-12-05: "if the reset time is higher than 5 hours it should turn
  the PC [off], and if it's equal or less it should wait"; `resetWait`), so a session limit keeps
  the computer on while a weekly one lets it turn off, its chat staying in Active and going on once
  the app starts again after the reset. Workflow runs this computer drives. A reply running on
  another computer holds nothing unless this computer sends a message queued behind it, and neither
  do servers and monitors a reply left running, screens' jobs, messages kept after a stopped or
  failed reply, chats a usage limit stopped that you moved to History or snoozed, which wait for you
  ([USAGE.md](USAGE.md#going-on-once-the-limit-resets)), or paused workflow runs.
- **Staying awake:** while the watch is on, the computer does not sleep, though the display may
  turn off. Windows' power plans put a computer without input to sleep after a while, however
  busy its programs are, which would stop the chats it waits for. A Codex reply in Persistent mode
  keeps the computer awake the same way for as long as it runs, with the watch on or off, since it
  rests for hours between its checks. The watch waits for it to end, as for any reply.
- **The countdown:** once nothing is left, the window counts down a minute, with Cancel and Shut
  down now, and a desktop alert when the window is hidden or another app is in front. Work that
  begins meanwhile ends the countdown, and the watch waits again. Cancel turns the watch off.
- **Turning off:** the window saves drafts and chats and publishes them through the relay, the app
  releases parked CLIs as Quit does (without installing a downloaded update) and stops screens'
  jobs, then turns the computer off. It refuses while a reply runs here, and the watch then waits
  for it. Apps still open close without saving, since an app asking about unsaved work would
  otherwise keep the computer on all night. If the computer is still on two minutes later, the
  window says so and the watch is off.
- **Kept where:** the watch lives in the app's memory, so a reload of the window, or the window
  rebuilt after WebView2 ended, takes it up again; every start of the app begins with it off. A
  server host has no button, and the Viewer cannot turn a computer off.

- **Windows** turns off with `shutdown.exe /s /f /t 0` and stays awake through
  `SetThreadExecutionState` (`ES_SYSTEM_REQUIRED`).
- **macOS** turns off with System Events' `shut down`, which needs permission to control System
  Events once and which an app can cancel, and stays awake with `caffeinate -i -w <app>`.
- **Linux** turns off with `systemctl --no-ask-password poweroff` and stays awake with
  `systemd-inhibit --what=sleep`.

Debug builds never turn the computer off: they record the request in `shutdown-dry-run.txt` in
the app's data folder instead, so development and native QA follow the whole path safely.

## After a restart

A reply ends as its computer restarts, turns off or loses its power, and as Agent Studio is quit,
closes to update or ends by itself. Until 2.0.4 its chat then looked like one that had ended: the
start moved it to History, and its user had to find it and write "continue" (asked for on 2026-12-28,
after a restart that cut off eight chats; of five ways drawn they picked the one in the chat itself,
"1E"). Now such a chat waits for you, in 2.0's window and on the phone:

- **In the chat:** below what its agent said last a card says what stopped and when, and what it was
  at, such as **Cut off as the computer restarted**, 20:46, running the tests of the core.
  **Continue** has it go on from there, and **All 5** has every chat that waits so. Nothing goes on by
  itself, since what a chat ran may be what stopped the computer: one cut off again within an hour
  says **Cut off twice in 9 minutes**, and its agent is told so as well.
- **In the lists:** the chat stays in Chats after the start, amber, and needs you as a question does:
  its row, its tab, Now and the badge on the app's icon say so, and Now has Continue as well. A chat
  that you moved to History stays there.
- **What its agent hears** with Continue: what stopped, when, that its last command, its sub-agents
  and its background work ended with it and may have left things half done, and how often it happened.
  It hears too where the computer restarted after Agent Studio was closed, as a Mac closes it for a
  restart, and the same where you write something of your own instead, such as "continue", from
  whichever device.
- **What you had queued** behind the reply waits until the chat went on, and goes after that. No idle
  chat of these is compacted either.
- **Chats an agent started** go on with the one that started them, before it, so that it finds them at
  work. One whose starter had ended, that another stop had cut off before, or that you put away waits
  for you itself.
- **A question it had asked** can still be answered, and the chat goes on with your answer, or once you
  answered each of several. Where it had gone on by then, as from your phone, it says that the answer
  came too late. A plan to approve is shown again instead, by the agent that goes on.
- **A chat of another computer** goes on there. While that one cannot be reached it says so, and the
  chat stays as it is.
- **A workflow's chats** go on by themselves, as their workflow runs its step again.

What stopped is told from the files at the next start: the last save of a chat dates it, which a
running one makes every few seconds, and a computer that began since then is what stopped. An app
that ends in good order marks its replies itself. Once the chat went on a quiet line says so, **Went
on after the restart**, or where the reply was cut off if you went on with words of your own.

Not covered: what a chat had left running after its reply had ended, such as a Monitor or a server.

## Restarting the computer

**Restart…** stands where a restart is what helps ([below](#when-powershell-does-not-start)). It has
each chat save first (the user's pick "3C" of the ways drawn, 2026-12-28):

- **Each chat hears it** with its next call, or at once in Codex: that the computer restarts, and to
  save where it stands and end its reply. The dialog lists them with how far each is. One that takes
  long can be left (**Don't wait**), and one that nobody can tell, as one of Gemini's or one that
  waits for a command that hangs, is waited for or cut off, and says which. A chat is ready once what it said last is in
  its file: one whose reply cannot be saved, as on a full disk, says so. Where that shows only at the
  end, with the replies the restart itself cuts off, it stops there and says **Not every chat could be
  saved.**, and comes once you press **Restart now** again.
- **Closing the dialog** only hides it. **Restarts soon**, above the foot of the sidebar, leads back to
  it, and so does Ctrl K.
- **Once all are ready** it counts down three seconds, shows itself again for that, and restarts the
  computer, unless a chat works again by then, which is waited for. Where something you wrote cannot be
  saved, it says what, and restarts only once you press **Restart now** yourself. That waits for nobody.
- **Meanwhile** everything else goes on: you can write in a chat and answer what one asks, from your phone
  too, and it is waited for. Only what you had queued, and chats that wait for a usage limit, stay as they
  are until after the restart.
- **Cancel** ends it at any time, also while the dialog opens and while your drafts are saved, and says
  so once the computer does stay on: the chats that had saved go on by themselves, but for one that asks
  you something. A chat that its own Monitor or another session wakes after it had saved is told again,
  waited for, and waits for you after the restart all the same.
- **After it** each chat waits with its card, **Ended for the restart**, saved where it stood. Agent
  Studio opens again by itself once you signed in (Windows' `RunOnce`; after any other restart only
  with Start with Windows), and Continue has them go on.

The computer restarts as from its Start menu: another program with unsaved work can hold it, and where
it does not come after all, two minutes later or as you call it off in Windows, the window says so. What
the chats ran was ended for it by then, so they wait for you as after a restart, and their agents hear
that the computer stayed on. Only the released app restarts it: any other build, and every test,
records the request in `restart-dry-run.txt`. A server cannot be restarted from here, nor can a phone
restart a computer.

## When PowerShell does not start

A command that waits for a PowerShell which does not start waits for good, and says nothing. On
2026-12-28 eight chats waited an hour so ([DIAGNOSTICS.md](DIAGNOSTICS.md#powershell-does-not-start)
has the cause and how it is noticed). Now the chat says so below the command, some 45 seconds after
it began (the user's pick "2B"): **PowerShell does not start**, since when it waits, and that only a
restart of the computer helps, with **Restart…** and **Stop the command**. The chat needs you
meanwhile, in the lists, on Now and on the app's icon. A command that got going by the time you press
is left alone, and where only one of Windows' own PowerShell and the newer one starts again, the chats
that waited for that one say so. With the command stopped its agent and its
sub-agents hear why and go on with what needs no PowerShell, what that reply still starts in one is
ended as well, and Claude Code's own PowerShell tool is refused until one starts again, which the agents
hear too. A command that could not be ended keeps its card. Windows and your phone tell you once if you
are elsewhere.

## How it works

- `src-tauri/src/tray.rs` owns the setting, the icon and its menu. The close request in
  `src-tauri/src/lib.rs` hides the window while the icon is shown; otherwise, and after Quit, it
  takes the original path in `release_owned_work`, then closes the window and ends the app.
  Reload window calls `reload` in `src-tauri/src/window_recovery.rs`, as Ctrl+R does from
  `src-tauri/src/reload_key.rs` (docs/DIAGNOSTICS.md).
- A hidden window keeps its page running: WebView2 still considers it visible, so timers and
  relay polls are not throttled, while the window loses focus. Alerts are suppressed only for the
  chat on screen in a visible, focused window, so they appear, and the relay stops suppressing
  that chat's phone pushes.
- Tray menu handlers are app-wide and never removed, so the menu handler is registered once at
  startup, and the icon is built and removed on the main thread.
- On Windows the icon loads the small drawings from the application icon (`icons/icon.ico`, the
  executable's icon resource) at the tray's size, 24 pixels at 150% scaling, instead of scaling
  the 32-pixel window icon.
- `tauri-plugin-single-instance` is the first plugin, so a second launch signals the running app
  and exits before it opens a window or reads saved data. The running app shows, restores and
  focuses its window.
- Shut down when chats finish: `src/lib/shutdown-watch.ts` holds its rules (`unfinishedChats`,
  `watchStep`), `src/lib/shutdown-watch.svelte.ts` looks at the work left every two seconds while
  it waits and every second while it counts down, and `ShutdownCountdown.svelte` is the countdown.
  `src-tauri/core/src/shutdown.rs` keeps the watch and the request that holds the computer awake,
  reports the chats of the replies in the run registry (`shutdown_watch`), and turns the computer
  off (`shut_down_computer`) after `release_for_shutdown` in `src-tauri/src/lib.rs`, which leaves
  replies alone. The countdown's desktop alert is the `shutdown` notification kind.
- After a restart: `src-tauri/core/src/cut_off.rs` holds what stops an app and marks what that cuts
  off, `server/restarted.rs` ends the replies the last stop interrupted, `sends/after_stop.rs` has
  chats go on, for a window here and for a phone (the relay's `goOn`), and `src/lib/after-stop.ts`,
  `src/lib/started-chats.ts` and `native/src/stops` show it. `restart.rs` is the restart, whose words reach the agents through
  the gate (`reservations/notices.rs`), and `powershell.rs` the sensor of commands that hang.

## Development

Development builds use the release identifier `com.vinicius.agentstudio`, so they share the
installed app's data and its single-instance lock. Starting one while the installed app runs,
even hidden in the tray, shows the installed window and exits: quit the installed app from its
tray icon first. Native QA identifiers such as `com.vinicius.agentstudio.tray-qa` are separate.

## Verification

- `src-tauri/src/tray.rs` tests: the setting defaults on and keeps a saved choice, closing hides
  only while the icon can bring the window back and never after Quit, and the reported status
  serializes without an empty reason. `tests/window-health.spec.ts`: before a reload the window
  saves its draft and names its chat, and the new window opens that chat with the draft.
- `src/lib/window-behavior.test.ts`: where the icon lives on each platform, whether closing keeps
  the app running (turned off, or no tray), and the reported shape.
- `tests/background.spec.ts`: the Settings switch saves, survives a reload and restores itself
  when saving fails; an unavailable tray disables it with the reason, the only line Settings adds
  to it; macOS names the menu bar.
  `tests/app-updates.spec.ts` checks that the Viewer has no Background section.
- `scripts/tray-native-smoke.mjs` drives an isolated build of
  `scripts/native-tray.tauri.json` (CDP 19751). `scripts/tray-native-helper.ps1` sends the tray
  icon's own callback messages, as Explorer does, so the pointer never moves, and chooses menu
  items with the menu's keyboard handling. `npm run start:windows -- -SecondInstance` launches a
  second copy and reports whether it handed over. Pass `--reply` for one real Claude reply that
  must finish while the window is hidden and leave its alert in Windows' notification history.
- Shut down when chats finish: `src/lib/shutdown-watch.test.ts` (what holds the watch, the
  five hours a usage limit's reset may be away, its states and the time left), the power button's
  test in `tests/usage-limits.spec.ts` (a reset five hours and five minutes away lets the countdown
  begin, one under five hours away holds the watch), `src-tauri/core/src/shutdown.rs` tests (running chats counted once, shutdown.exe's
  exit codes, the reported shapes, the thread that keeps the computer awake) and the `shutdown`
  notice in `src-tauri/core/src/notifications.rs`. `tests/shutdown-watch.spec.ts` follows the button
  through a running reply, the countdown, Cancel, a reply that begins during the countdown, Shut
  down now, a reload, a refused shutdown and a server host. `scripts/shutdown-native-smoke.mjs`
  drives a debug build of `scripts/native-shutdown.tauri.json` (CDP 19893) through the same path
  to its dry run, and checks that the computer is held awake whenever no other program holds it.
