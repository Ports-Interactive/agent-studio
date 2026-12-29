# A chat that a limit stopped goes on by itself, unless its user put it away

Holds since 22 October 2026, and for chats that were put away since 5 December.

**What was decided, by the owner.** Once the limit resets, the app has the chat go on. A chat that its user moved to History or snoozed meanwhile
stays there. After the reset it waits at the top of the list, to be continued or dismissed.

**Why.** Somebody who works with many agents is not there at the minute of a reset. But what they put away is put away: such a chat should not come
back by itself, and the user has the "option to either continue them or dismiss them". Only they do that: "when it hit usage limit it shouldn't
immediately go to history, just if I manually do so". So the start of the app, which moves all other chats to History, leaves these where they are.

**Its row.** "Show a icon when the chat had hit it's usage limit and don't count it as pending." It waits for its limit and not for its user, so no
number counts it.

**How, chosen by an agent.**

- **On the computer that runs the chat,** by the app and not by a window, since a window may be closed. The plan is saved with the reply, so every
  device shows it and can call it off. A plan that was called off stays off in every merge of the sync, whatever another device says.
- **A minute after the reset,** and only once the account was read again. A provider may still refuse for a moment, so each time that comes to nothing
  doubles the wait, to 32 minutes at most.
- **As a message,** "Continue where you left off.", which the agent reads as its user's and the chat shows as the app's.
- **On the same account.** The app never moves a chat of the user's to another one; only a workflow, which waits for resets itself, may go on with
  another for its own chats. Its user does, or an agent that starts chats can give the rest of the work to an account with more room before its own
  runs out.
- **With no reset named anywhere,** as for credits that are used up, nothing is planned, and the chat waits for its user.

A workflow waits for resets itself, so its chats have no plan of their own.
