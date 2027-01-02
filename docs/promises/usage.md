# Usage, limits, costs and time

What whoever uses the app can count on where it tells of an account's limits, of money and of time. A change that breaks a line here is a fault,
unless the owner asked for it. **1.x**, **2.0** and **the phone** say where a line holds; without one it holds in all three.

## Nothing is spent by itself

- Looking at limits, credits, costs or times asks no model and spends nothing. The app buys no credits, turns no extra usage on and uses up no reset.
- **A reset credit of Codex goes only after a question that names the account.** It is offered once 90% of the 5-hour or the weekly limit is used.
  While the app stays open, an attempt whose outcome is unclear is made again as the same one, so no second credit goes.
- Each CLI asks with its own login, and the app reads none. Only Codex in WSL asks with the login lent to it from Windows ([Accounts](accounts.md)).

## What an account has left

- The numbers are the provider's own, for the whole account: what was used outside the app counts in them.
- **What a provider does not tell is unknown, never 0%.** A limit that an account does not report shows nowhere. Until the first reading has come, its
  limits wait in their places without a number.
- They move while Claude or Codex works, as a reply ends, every minute while they can be seen, and as one comes back to the app. That goes for
  accounts on another computer too.
- **The last reading stays until a newer one is there,** also from one start of the app to the next, so that nothing begins empty or jumps while the
  accounts are read again. It is kept on this device alone and goes with neither the sync nor an export. **The phone** forgets it with the sign-out.
- A reading that cannot be renewed says that it was the last one reported, and so does one whose limit has reset since. The app never says that a
  limit is free again before the provider did.
- Once Codex says that another login took an account's place, nothing of the earlier one's limits shows.
- The list in which one chooses the account of a chat shows what each of them has left.
- What a Codex workspace tells its users shows as plain text, and nothing in it is opened.
- Fable's own weekly limit shows in chats with Fable. **2.0** shows it in every Claude chat, unless Customize says "In Fable chats".
- **2.0:** the button of Usage at the foot of the sidebar opens the limits, whichever page of Usage was open last, and leads back to the chat from there.
  The computer's meters beside it open Computer.

**Credits.**

- A balance of Codex has two decimals, cut and never rounded up. The dollars beside it are an estimate at US$0.04 a credit and say so.
- Of Claude's extra usage it shows what was spent this month, the cap, and what is left under it, in the currency Claude names. What is left under the
  cap is never called a balance, a cap that nobody told is not taken for none, and an amount without a currency stays unknown.

## How far it should be by now

- **Wherever a limit shows, it says how far what is used is off what is expected by now:** "6% over", "23% under", "on pace" or "used up", with that
  distance in color on its bar. Pointing at it says the rest: how much is expected, by when, and when the limit resets.
- Of a weekly one that is shared out by days that end at the hour of its reset, so a night's sleep costs nothing, and anything within today's share is
  on pace. A 5-hour one goes by the time that is gone, with 5 points to either side.
- It says how much is left for each day until the reset, or for each hour of a 5-hour limit.
- It goes by the moment of the reading. An old one never looks better because time went by, and one that cannot be renewed has no pace at all: it is
  gray, and says that it was reported last.
- It is advice. The app holds nothing back for it.

## When a limit stops a chat

- What the reply did until then stays, and the provider's own line says which limit it was and when that resets. **2.0** names the limit and has the
  line as one points at it. It never stands as the agent's answer.
- **The chat goes on by itself a minute after the reset,** on the computer that runs it, as long as the app runs there, with a window or without.
  Every device shows when that is, and each of them can call it off, for good.
- If the limit is still used up then, it waits for the next reset, and if the account cannot answer, until it can. A provider that goes on refusing is
  asked less and less often, up to half an hour apart.
- The chat says that the app sent the message, not its user, and the agent goes on in the session it had.
- **A chat its user put away meanwhile, into History or snoozed, never goes on by itself.** Once the limit has reset, and a snooze is over too, it
  waits at the top of the list to be continued or dismissed: under "Limit reset", in **2.0** under "Back again". Only its user puts a chat away: when
  the app starts and moves the others to History, one that waits to go on stays where it was.
- Nor does it once its user called it off, wrote something, tried again or went back past that reply. Forks, copies from a conflict of the sync, a
  stopped `/compact` and the chats of a workflow, which waits for resets itself, don't either.
- Where nobody says when the limit resets, as with credits that are used up, the chat waits for its user, but no number counts it: only its row says
  so, until they go on with it.
- Until the limit lets go, the chat's row says so and the chat is not counted among those that wait for their user. One that has not gone on five
  minutes past its time counts again: a sign-in is missing then, or its computer is off.
- The app never moves a chat of yours to another account by itself; only a workflow does with its own ([Workflows](workflows.md)). Where its agent has
  others there, one press leads from the stopped chat to them. In **2.0** one that is pressed under "More room on this computer" has the stopped chat
  go on at once.

## New chats on the account with the most room

- Off until it is turned on, for each device apart. While it is off, new chats start on the account that was chosen last. **2.0** can also name one
  for the new chats of each agent.
- Turned on, whatever begins without an account starts on the one of its agent, on its computer, that has the most room: new chats, the steps of a
  workflow, the chats an agent starts. How accounts compare is the owner's wish: [which account a new chat
  takes](../decisions/which-account-a-new-chat-takes.md).
- **Only accounts that are checked are ever taken,** also when all of those are used up. One that is left out stays there to be chosen by hand. The
  check is for one computer: the same account can take part on another. In **2.0** it counts for the computer that is chosen above the list, and for
  all of them under All. Where none of an agent's accounts is checked on a computer, new chats start there on the one chosen last, and a workflow may
  take any.
- **The account never changes under what somebody wrote,** nor while the list of accounts is open. One chosen by hand stays for that chat.
- An account the app chose is never remembered as its user's choice.
- Chats that exist, their queued messages, retries and forks keep their account.
- It shows what the checked accounts used together, each counting the same, beside what is expected of them, and changes that once all have answered.
  **1.x** and **the phone** have it in Connections and in Settings for each computer, **2.0** in Usage for one computer or all.
## What a reply, a chat and everything cost

- **A cost is an estimate:** what the provider's list prices make of it, never what a subscription charges. What is not known is never shown as 0 and
  never worked out from a limit: **1.x** and **the phone** say "Not reported", **2.0** shows nothing there.
- A Claude reply shows what it cost by itself, not what its chat had cost before. Older replies that saved more are put right as they are shown, and
  what was saved stays as it is. Those from before 22 September 2026 tell only what the chat had cost so far: **1.x** and **the phone** call it that,
  **2.0** shows it as the reply's.
- Codex goes by its credits at US$0.04 each, Gemini by the list prices of its API. **2.0** shows that under the reply too, with "~", **1.x** and **the
  phone** only in the Cost report.
- Sub-agents count with the reply that started them. **1.x** and **the phone** say where the sum of a chat lacks a reply.
- **How much of a limit a reply or a chat used is an estimate,** and says so with "≈": [what a chat used of a
  limit](../decisions/what-a-chat-used-of-a-limit.md).
- What an account's credits did while a reply ran is shown as the account's, since other chats and devices use it too. It is never added to what the
  chat cost.
- **The Cost report** counts every reply of the workspace, whichever computer ran it, and one that a fork copied once, by account, by model and by
  time. It opens on 7 days and on cost, and says how many replies have none. An account and a model keep their color, whatever else is chosen. One
  comes back from it to the chat with its draft.
- Nothing of these estimates is saved, synced or exported.

## Where the time went

- **The parts of a reply's time add up to the time it took.** Each moment counts for the one thing the reply waited on, and waiting for its user, for
  the computer or for background work stands apart from the work.
- Steps and notes are the agent's own, never guessed from its calls.
- Time that nobody recorded says so: replies from before 24 November 2026, those of Gemini, and imported ones. **2.0** says it only in the list behind
  the bar of a chat, and counts it as "The rest" in that bar itself. One that was cut off lacks its last minute at most.
- Any report can be copied as text. **2.0:** agents of Claude and Codex can read the report of every chat themselves: times, steps, commands, and the
  first line of each message and comment, never an answer. They can change nothing by it.
- **2.0** also shows over time how long chats take: the average one and all replies by what their time went to, the typical one, and what made the
  difference from before. Its averages are of the chats a person began, each on the day of its last reply: none of a workflow or of another agent, and
  none that is at work ([how long chats take](../decisions/how-long-chats-take-over-time.md)).

## How full a chat is

- It counts what the provider measured of the chat's latest request, also while the reply still runs. Words that are being written never move it.
- **It never guesses.** Before a first measurement, and after a compaction until the next one, it has no number. A `/compact` of Claude is measured at
  once, one of Codex by the next reply.
- Where it is known at what size the agent compacts the chat by itself, the warnings and the room that is left go by that point: "Compacts next"
  stands there before the bar is full, and it is not the end of the chat.
- It warns from 80% of that and again from 90%, and earlier where three more exchanges like the last ones would fill it.
- A Claude chat says until when its prompt cache is kept. A message after that costs several times what it would have before.
