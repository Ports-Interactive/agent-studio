# Several devices, and the phone

What whoever uses the app can count on where several computers, a server and a phone belong together over a relay of their own. A change that breaks a
line here is a fault, unless the owner asked for it. **1.x**, **2.0**, **the desktop** (both windows) and **the phone** say where a line holds;
without one it holds in all of them. Accounts and their logins are in [accounts.md](accounts.md).

## What goes over the relay, and what doesn't

- Without a relay everything stays on the computer, and nothing is missing there but the other devices.
- What goes over it: the chats with their images, the messages that wait, the names of computers and accounts, templates, workflows, instructions
  written in the app, how the list of chats is arranged, and unsent drafts. Each computer also tells the other devices which of its accounts are
  signed in and what they have left, which the relay writes down nowhere. Never a provider's login, the key of the workspace, or how one device looks.
- Projects stay on their computer. A device that shows a file asks that computer for it, and the relay passes it on without keeping it. What a reply
  recorded of its work, its edits among it, goes with its chat.
- Whoever runs the relay's server can read the chats on it: they are not encrypted against its owner. Text on its way to a phone's alert is, so the
  push service cannot read it.
- A relay is only spoken to over HTTPS, but for one on this very computer. The key never follows to another address.
- Windows keeps the key among its own secrets, for this user alone, and the app finds its relay again at each start, after an update too. So does a Mac
  with **2.0**. On Linux, and on a Mac with **1.x**, the key is asked for again after each start.
- Leaving the relay keeps every chat on this computer, and the other devices keep theirs. While a reply runs elsewhere for this device, or here for
  another, it stays joined and says so. Signing out of the phone's page is the same.

## Nothing gets lost between devices

- The app goes on without a connection. What changed meanwhile goes out once there is one again.
- A change in a chat sends what changed and the words of the chat. What its replies did and the pages they showed, nearly all of a long one, go over
  once.
- What two devices changed in different things comes together. Where both changed the same chat otherwise, both are kept, and one is called "(conflict
  copy)".
- What arrived counts as arrived, also where the connection broke or the app was closed before the device heard so: it is not taken for another
  device's change, and what one changes once more stays one.
- A reply that is merely further along on one device never makes a copy, and in a copy no reply goes on running.
- A chat deleted on one device goes everywhere, unless another device wrote in it meanwhile. So does a computer or an account, unless another device
  connected it meanwhile.
- A template that two devices changed is kept twice. Where two devices changed the same computer or account, syncing stops and says so. Taking the
  relay's settings then writes a copy of this device's first. What is changed here as the other device's change comes in counts as the later one.
- A new computer gets the newest chats first and says how many are left. Cut short, it goes on where it stopped, and what happens there meanwhile goes
  out all the same.
- A chat this version is too old to read stays on the relay: neither changed nor taken for deleted.
- A chat with an image that nobody online has waits with a notice, until the computer with the image is back.
- A computer stays with the first workspace it joined, also after it left the relay. Another's key is refused before anything is sent or replaced, and
  so is a relay at another address, or one whose data was put in place of the old.

## Chats on another computer

- A chat runs on the computer it belongs to, with that computer's account, files and tools, whichever device writes in it.
- The app has to run there. Its window may be closed, and one that hangs or reloads changes nothing.
- A computer that hasn't been heard of for 15 seconds is shown as offline, and one that sleeps is offline: nothing from elsewhere wakes it. The app
  keeps it awake only for Codex's Persistent mode and while Shut down when chats finish is on, so for long work its sleep has to be turned off. What
  was chosen there stays chosen, and nothing moves to another computer or account by itself.
- **A reply goes on** when the device that asked for it is closed, asleep or offline, and when the relay is away or starts again. It shows as running
  meanwhile, and the chat has all of it once they are back. Only the computer that runs it says how it ended.
- A computer that hasn't been heard of for 45 seconds, while the relay is there, is taken for gone, and what was asked of it ends with that. If it
  went on after all, the reply shows as it stands there as soon as that computer is back.
- What was asked of another computer is never done twice by itself, also after the relay restarted. What never came there says so.
- Stop reaches a reply on another computer that was asked for from elsewhere, also after the relay restarted. One whose message that computer sent
  itself, as it sends every message that waited, can only be stopped there, and Stop says so ([plan](../plan.md)).
- A server of one's own can be one of the computers. Its chats go on while every other computer is off, and before it updates its app it waits until
  none of them replies.

## The phone

- It shows and steers, and runs nothing itself: every reply, folder and file is some computer's.
- It opens on signing in, with the key of the workspace, and shows nothing of a chat before the relay confirmed who it is. The key is not kept.
- Whoever opens it at least once in six days stays signed in, also over updates and restarts of the relay.
- Signing out takes every chat, draft and image from that browser. All that the relay has comes back with the next sign-in.
- The same goes for a browser in which another tab signed in to another workspace: it shows nothing of the one before.
- What the phone holds is not encrypted against somebody who can use the same browser. People who share a device take a browser profile each.
- Closing or reloading it stops nothing.
- What was changed on it without a connection, such as a move to History, goes out once there is one, also after it was closed. A message waits in its
  box until there is one. One that failed on its way says so in its chat, and never goes later by itself.
- It never makes a copy of a chat that it only received, and never brings back one that was deleted elsewhere.
- Every chat is in its list with its answers. The work behind them (commands, reasoning, edits, pages) comes as a chat is opened, and is whole in what
  one forks or exports. While the chat is shown, a step of its reply loads only what came with it.
- It loads nothing from the sites a reply links to. Their little icons come through the relay, which is told only the site's address.
- A new version takes over once the page was closed, and never in the middle of something.
- It can be installed from the browser, before signing in too, on an iPhone by Share, Add to Home Screen. A browser on a computer is also offered the
  app for Windows, where the server has it.
- While all is well there is no word about the connection. A lost one, a sign-in that is needed and a server that doesn't answer say so, and it tries
  again by itself.
- Which alerts reach it, and when one is taken back, is in [notifications.md](notifications.md). On an iPhone they come only once the page stands on
  the Home Screen, and a device that signed out gets none.

## On a small screen (the phone)

- The message box of an open chat rests as one line ([chats.md](chats.md)), with the limits below it. A touch on it opens it at the end of what was
  written. So do `/model` and `/reasoning`, and whatever puts something into it, as a fork or a waiting message that comes back. After a message went
  out, or a touch elsewhere, it rests again.
- Opened, it has all that it has on a computer.
- The list of chats comes with a finger from the left border, or with its button, and follows the finger. Scrolling sideways in something else never
  opens it.
- Neither the keyboard nor the bars of the system cover anything, and zooming with two fingers stays the browser's.

## Several people on one relay

- Each person has a workspace of their own with a key of its own. Nobody sees another's chats, computers, accounts, drafts or alerts.
- Whoever has the key of a workspace shares all of it, and can have things done on its computers.
- There is always exactly one workspace that administers the others. It names them, makes them new keys, closes them, and can hand that over in one
  step. It sees no chats of theirs. But who can make a new key could also use it: give that role only to somebody trusted with everything.
- A new key is shown once and can be looked up nowhere. It signs out every device of that workspace and no other.
- Closing a workspace shuts its devices out at once and keeps its chats. A new key opens it again.
- The workspace that administers can neither close itself nor change its own key. The relay's first key is changed on the server alone.
- A server that is one of the computers belongs to the relay's first workspace alone.
- What a phone was already told, or a computer already has, cannot be called back.
