# Accounts and computers

What whoever uses the app can count on for their accounts, the computers they are on, and what those accounts share. A change that breaks a line here
is a fault, unless the owner asked for it. **1.x**, **2.0**, **the desktop** (both windows) and **the phone** say where a line holds; without one it
holds in all of them. What goes from device to device is in [sync-and-phone.md](sync-and-phone.md).

## Logins

- A login belongs to the agent's own CLI. The app never reads or copies a Claude login, and no login is ever saved by the app, written into a log or
  an export, or sent over the relay.
- One login is lent: Codex in a WSL distribution uses the login its account has on Windows. It stays in memory, and nothing of it is written in WSL.
- Looking how an account stands never costs it its login, but for a Claude account in WSL, where it still can ([plan](../plan.md)). The app signs
  nobody out by itself.
- An account that is gone, signed out or offline is never quietly replaced by another. The message stays where it was written, with the reason.
- Keys and tokens in the computer's environment are not used by an account that was added in the app: that one answers with its own login. A key in
  the settings that Claude's or Codex's accounts share counts for all of them.

## Signing in

- Only the provider's page opens, in the browser, and never a terminal. Gemini alone needs a console window for it. (The desktop.)
- Where that page ends with a code, the code is entered in the app. Pages and codes are never saved.
- Signing in waits for nothing: not for running replies, nor for a check, nor for another sign-in. Only a missing CLI stands in its way, and the app
  says so.
- Codex signs in one account at a time on a computer. A second one ends the first, which says that it was replaced.
- A sign-in nobody finishes waits until it is cancelled, begun again, or the app quits. Reloading the window doesn't lose one on this computer; one
  for another computer, as all from the phone are, has to be begun again then. One that failed says why at its account, and trying again never makes a
  second account.
- An account counts as signed in once its own CLI says so. A check that failed is called that, and never "signed out" or "not installed".
- Where one picks who answers, an account that has to sign in says so, and choosing it leads straight to its sign-in.
- Claude and Codex accounts of another computer can be signed in from here, also from the phone, while the app runs there. Nothing opens on that
  computer. New ones can be added there the same way, but not inside its WSL.

## Which accounts there are

- Who is signed in to a CLI in the terminal is there from the start, without setting up anything. Who signs out there, or in as somebody else, has
  done so in the app too.
- That login is added by itself only while its agent has no account on that computer. Removed, it stays away for as long as another account of the
  agent is there.
- Any number of accounts of one agent can be added, each with a login of its own. Further Gemini accounts only on Windows itself: not in WSL, on a
  Mac, on Linux, or from another device.
- If Antigravity ever stops keeping two Gemini logins apart, the added account refuses to answer and says why. It never answers with the computer's
  own login.
- An account has one name on all computers. Whoever renames it can keep the new name to one computer: from then on those are two accounts, with their
  costs apart. A Codex account and the WSL one that borrows its login always share a name.
- Every account has a color, the same on every device, wherever the app marks it. It comes by itself, so that accounts that stand beside each other
  differ, and stays as others come and go.
- A color the user chose is never replaced by one the app gave. Of two choices the later one holds.
- Removing an account asks first. Its chats stay, and so do its login and its files on that computer. In **2.0** it can be taken back right after.

## WSL (the desktop, on Windows)

- Each distribution shows up by itself as a computer of its own. It needs no app and no pairing inside.
- Once Claude Code or Codex is there, the accounts of Windows join it by themselves, with their names. Each does so once: one that was removed there,
  or got a name of its own, never comes back by itself.
- A Claude account signs in once inside the distribution. A Codex account that is signed in with ChatGPT on Windows not at all; one with an API key
  can't be used there.
- A missing CLI is installed at a press and never otherwise, by its provider's own installer. A failure says why.
- Nothing of the app ever ends a distribution. Only the user does, in **2.0** from its menu, after a question that says how many replies end with it.
- Stopping a reply ends all that it started in the distribution, and nothing else there.
- A distribution that doesn't answer is never waited for in silence. The reply says so after ten seconds, gives up after two minutes with what to do,
  and can be stopped at any moment before.

## What accounts share

- An account added in the app uses the same instructions, skills and MCP servers as the terminal and the provider's own app on that computer, and
  Claude's the same memories. A change made in one of them holds in the others from their next reply. A Codex account reads the computer's memories
  too, and what it remembers itself stays its own.
- Claude's accounts also share settings, plugins, agents, commands and past chats that way. Codex's share settings, rules and hooks, and keep their
  chats to themselves: those don't show in the Codex app or the terminal. In WSL, Codex's accounts read the instructions, skills and servers and share
  no settings.
- Never shared: the login, the sign-ins to MCP servers, and what the provider keeps for that account. A server that needs a sign-in asks for it once
  for each account.
- Beginning to share never replaces anything the computer had. A file that differs is kept in the account's own folder, under `before-sharing`.
- Windows asks for its permission once each time the app runs, for all accounts that need it together, and once more for one that is added later.
  After a no, the account keeps its own settings and instructions, the app says so, and a press asks again. All else is shared all the same.
- Each account can share with another account on that computer instead, or with nobody. That can be chosen while no reply runs on this computer, and
  holds from the next one. What a chat read before stays in that chat.
- A terminal's login that is set to share with nobody becomes an account of its own and signs in once more. The terminal stays signed in and as it
  was, and the chats go on.
- An account whose source is gone can still sign in and show its limits. Its chats get no reply until another source is chosen, and say so.
- Gemini's accounts share their instructions and MCP servers. Their skills and settings are each their own.
