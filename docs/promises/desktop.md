# The desktop app: closing, stopping, starting, going back

What whoever uses the app can count on as its window closes, stands still or comes back, as the computer stops, and as one goes back in it. A change
that breaks a line here is a fault, unless the owner asked for it. All of it is about **the desktop**; **1.x**, **2.0** and **the phone** say where a
line holds otherwise.

## Closing the window

- **Closing only hides the window.** Replies run on and are saved, queued messages go, alerts and the chime come, and phones and other computers can
  still have chats run here.
- Hiding never ends work and never installs an update.
- A click on the icon in the tray, the Dock's icon or starting the app again brings the window back. On a Mac the icon is in the menu bar and opens a
  menu.
- **The app runs once.** A second start shows the running window and ends, also where one is 1.x and the other 2.0, so the same chats are never open
  in two apps.
- Settings, Background turns this off for this computer alone. The icon goes then, and closing the window quits.
- Where a computer can show no icon, closing quits as well, and Settings says why. 1.x on Linux needs an AppIndicator library for it, and GNOME an
  extension: without that one the app runs on unseen after its window closed, and starting it again brings the window back. 2.0 has no icon on Linux
  yet.
- **Only Quit ends the app,** in the icon's menu. Drafts and changes are saved first, replies that run here end, and a downloaded update is installed
  where none ran, without opening the app again. On a Mac **2.0** does the same for Quit in the app's menu and in the Dock's, and as its user logs
  out. **1.x** ends there at once: it waits for no save and no reply, and installs no update.
- **2.0** can start as the user signs in, off unless they choose it. It opens in the tray then, without its window, and turning it off in Windows'
  Task Manager counts as well.

## A window that stands still

- **Reload window** in the icon's menu, and Ctrl+R, build the window again while every reply runs on. The chat that was open opens again, with its
  draft.
- In 1.x on Windows Ctrl+R works even where the window takes no keys, and belongs to other programs again as soon as they are in front.
- On Windows a window that draws nothing for a minute while somebody works at it is built again by itself. One that is hidden, behind another or that
  nobody uses is left alone.
- **1.x** also comes back by itself on Windows where the browser beneath it ended or went silent for a minute, and never gives up trying. If the app
  does not answer the window for some 20 seconds, the window says so and offers Reload window.
- **A save that fails is said.** After 30 seconds without an answer the window says "Changes are not being saved."
- Closing and quitting wait some 2 seconds for a save, and not longer. In 1.x a message waits at most 10 for the changes before it, and is sent then
  all the same.
- **A fault of the app's own in a reply ends that reply alone,** which shows it as its error. What it had changed until then is kept and told as ever,
  and the chats beside it go on.
- If Windows has no memory to give, the app waits up to a minute for some rather than closing.
- What the app writes down of such trouble stays on this computer. It is never synced, exported or sent.

## After a restart, a crash or a quit (2.0 and the phone)

- **A chat that was cut off waits for its user.** It stays in Chats and needs them as a question does.
- A card at its end says what stopped, when, and what the agent was at. **Continue** has it go on from there, and one more button has all of them go
  on.
- **Nothing goes on by itself,** since what a chat ran may be what stopped the computer. Only a workflow's chats do, as their workflow runs its step
  again.
- One that was cut off again within an hour says how often, and its agent is told so too.
- The agent hears what stopped and when, and that its last command, its sub-agents and what it ran in the background ended with it. It hears the same
  if the user writes something of their own instead, from whichever device.
- What was queued behind the reply goes after the chat went on, and never before.
- A question it had asked can still be answered, and the chat goes on with the answer. If it went on meanwhile, the answer is said to have come too
  late.
- A plan to approve is shown again by the agent that goes on.
- Chats an agent had started go on with the one that started them. One whose starter had ended waits for the user itself.
- A chat goes on at the computer it ran on. While that one cannot be reached the chat says so and stays as it is.
- A chat that was moved to History stays there.
- What a chat had left running after its reply ended, as a Monitor or a server, is not brought back, and nothing says that it is gone.

**1.x** marks no such chat. Its reply says that it was interrupted when the app closed, the start moves the chat to History, and the user writes on
there.

## Commands that wait for PowerShell (2.0 on Windows)

- When no PowerShell starts any more, a chat whose command waits for one says so after some 45 seconds: since when, and that only a restart of the
  computer helps. The user is alerted once if they are elsewhere, on their phone too.
- **Nothing is ended without the user.** They choose Stop the command, after which the agent hears why and goes on with what needs no PowerShell, or
  Restart….
- A command that got going by the time they press is left alone.
- A slow computer never counts as this, however long a start takes.
- Commands inside WSL, those of a reply that has ended, and what the user runs from a code block are not watched.

## Restart… (2.0)

- **Every chat saves first.** Each hears that the computer restarts, saves where it stands and ends its reply, and the dialog shows how far each is.
- One that takes long can be left out, and one that cannot be told is waited for or cut off, and says which.
- A chat is ready only once what it said last is in its file. If one cannot be saved, the restart stops there and says so, and comes only if the user
  presses Restart now again.
- Meanwhile everything can be used, from the phone too, and closing the dialog only hides it.
- Queued messages, and chats that wait for a usage limit, wait until after the restart.
- **Cancel counts until the computer really restarts.** The chats that had saved go on by themselves then, but for one that asks something.
- Other programs are asked to close as for any restart and can hold it up. If it does not come, the window says so after two minutes, and its chats
  wait with Continue.
- After it the app opens again by itself as the user signs in, and each chat waits with its card.
- After any other restart it opens only with Start with Windows.
- No phone and no other computer can restart this one, and a server cannot be restarted from the app.

## Shut down when chats finish

- The power button at the foot of the sidebar turns the computer off once its chats have finished. Pointing at it says what it waits for.
- It is off at every start of the app. A server and the phone have none.
- **It waits for all this computer would still do by itself:** replies that run here, whoever began them, those that wait for an answer or for work in
  the background, queued messages, workflows, and a chat that goes on once its usage limit resets, if that is within five hours. A weekly limit days
  away lets the computer turn off, and its chat goes on after the next start.
- It does not wait for servers and Monitors left running, screens' jobs, paused workflows, messages held after a stopped reply, chats snoozed or in
  History that a limit stopped, or what runs on other computers.
- While it is on the computer does not sleep, though the display may turn off. A reply in Codex's Persistent mode keeps it awake too, with the button
  on or off.
- **A minute's countdown comes first,** with Cancel and Shut down now, and an alert if the user is elsewhere. Work that begins meanwhile ends it, and
  Cancel turns the button off.
- Drafts and chats are saved and handed to the other devices before the computer turns off, and it never does while a reply runs here. No update is
  installed on the way.
- **Other programs are closed without saving,** which the countdown says: one that asked about unsaved work would keep the computer on all night.
- If the computer is still on two minutes later the window says so.

## Shown as active while away (2.0 on Windows)

- **Off unless chosen,** in Settings, This computer, and for that computer alone.
- Slack, Discord and whatever else goes by how long ago the computer was used go on showing its user as active, however long nobody touches it. That
  holds with the window hidden in the tray, and again from the next start on. Quit ends it.
- Nothing is pressed, typed or moved for it: Windows hears that a key was let go which no keyboard has.
- **The computer stays awake and unlocked meanwhile, and its screen on.** Windows takes the computer for used, so it neither turns the screen off nor
  locks by itself, and the switch says so. An administrator can have Windows leave such signs out for its screen saver, which then comes and locks.
- A choice that could not be kept says so at the switch, since the next start would go by the one before.
- **A locked screen shows its user as away all the same.** Slack and Discord ask Windows for that too, and no app can change their answer.
- While a program that runs as administrator is in front it does nothing: Windows lets no other app give signs of use then, and says nothing of it.
- Whoever shows as active gets less on their phone: Discord tells it nothing, and Slack only where its user chose "Immediately, even if I'm active".
- Agent Studio itself is not fooled by it: a window that stands still while nobody is there is left alone, as ever.
- Nothing offers it on a Mac, where its user would have to let Agent Studio control the computer first, nor on Linux.

## Starting

- If Windows would put the app's data into another program's storage, as for a start from inside a packaged app, the app does not open and says how to
  start it. What is saved is neither read nor changed.

## Going back (2.0)

- **Each tab has a way back of its own.** The arrow before the tabs shows what was in the tab before, and so do Alt ← and the button at the side of a
  mouse, wherever the pointer is. Where no tabs stand above, the arrow is first in the head of the page, and leads through all that showed. The tabs
  are as they were once they stand there again.
- What shows again is as it was left: the line of the chat, the message that was not sent, the page of Settings, the side panel.
- What was opened in the place that shows and took all of its room is left first: a memory or a skill in its chat, a run in its workflow, the first run
  of a comparison by itself.
- It says where it leads as one points at it, and a right click lists all that was there before, each place once.
- What is open in another tab shows there alone and is left out, and so is a chat that was put away here or deleted. A tab that is kept open stays
  what it is.
- A restart keeps the way of each tab. One that closes takes its own along.
- On a Mac Option and ← go by a word where one writes, and go back anywhere else.
