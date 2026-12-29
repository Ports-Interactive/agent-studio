# Questions and plans

What whoever uses the app can count on where an agent asks them something, wants to fill in a form of a server, or plans before it builds. A change
that breaks a line here is a fault, unless the owner asked for it. **1.x**, **2.0** and **the phone** say where a line holds; without one it holds in
all three.

## An agent's questions

- **Nothing is answered for you.** No answer is chosen beforehand, none goes by itself, and the reply waits as long as it takes. What you press can be
  changed until you send it. One press sends only in **2.0**, and only if you chose that in Customize.
- **You can always answer in your own words,** instead of what is offered, or besides it where several answers count.
- **You can leave it to the agent.** In **2.0** that is Decide yourself: what you answered goes along, and the agent decides the rest. In 1.x and on
  the phone it is Skip questions, for all of them together.
- **An answer goes on with the very reply that asked,** from whichever device it is given. If it can't be delivered, what you entered stays, with the
  reason.
- **What you began to answer is there again** as you come back to the chat. A page that is reloaded begins anew, and **2.0** only as the app is
  started again.
- What stood in the message box stays there. In **2.0** what you send from it while a question holds the reply up is the answer: to every question
  that has none yet, or else added to the one you are at. A plan that waits goes back with it.
- A question shows as its agent writes it, and takes an answer once it is whole. Codex tells of one only when it is.
- What you answered is saved with the reply, and an agent that has to begin anew is told of it. **2.0** shows it, in a line for each question. In 1.x
  and on the phone the form is gone once it is sent. Then only an export has it, or the opened call in the work where Claude used its own tool to ask.
- Stop closes a question. After a stop from outside it [can still be answered](desktop.md), but not in 1.x.
- A Codex agent in Persistent mode asks and works on. Your answer wakes it, and skipping sends nothing.
- **No agent is to ask for passwords or keys here,** and Codex questions that are marked as secret are refused.

## What a server asks for

A server of the agent (MCP) can ask for values, or for a page to be opened. Gemini asks its own questions this way too: your answer goes to the agent,
and the chat keeps only that there was one, so an agent that has to begin anew does not know it.

- **The form names who asks,** and what you enter goes to that server alone. It is in no sync, no export and not in the saved chat, and the app tells
  no model of it. Kept is only who asked and how it ended. From the phone it goes through your relay, which writes none of it down.
- The form warns of passwords. A server that needs one has to use a page of its own.
- **Nothing is sent or opened by itself.** What the server suggests is only filled in.
- A page's whole address is shown before it opens. Only secure pages open, and those of this computer. Continue comes after you opened it and says
  that you are done there; whether it worked, only the server knows.
- Decline and Cancel are two different answers, and the server hears which it was.
- A form with rules the app doesn't know is refused, and the server hears it. No rule is left out in silence.

## Build and Plan

- **In Build an agent works with full access and asks for nothing.** What Claude Code still wants a person for is [refused at
  once](#what-stays-refused): a removal it holds to be dangerous, and whatever your own rules or hooks for Claude Code would have you asked about.
- **In Plan it proposes, and builds at your word.** The choice is the chat's own, counts from the next message and stays until you change it, which
  can't be done while a reply runs. Changing it leaves your draft, its pictures, the account and the folder as they are.
- What holds an agent back while it plans is its own plan mode. The app refuses what Claude asks to change meanwhile, which its tools for editing
  always do and a command hardly ever: one that writes can run.
- A plan that was cut short says so, and can't be built from. What was approved earlier is never a yes for later.
- The steps an agent ticks off as it works are something else. They approve nothing.

**Claude**

- It waits with the whole plan before your eyes. Your yes counts for that one plan and that one reply: the chat still plans with the next message.
- In **2.0** a plan goes back with what should change, written in the message box. In 1.x and on the phone it is Keep planning, and you say more in
  your next message.
- It may ask to plan first by itself, and waits for your yes there too.
- A plan that waited as a stop came from outside [is shown again](desktop.md) by the agent that goes on, but not in 1.x.

**Codex**

- Its plan stands whole at the end of the reply and starts nothing. While it is the last thing in the chat, one press has it built: the chat goes over
  to Build, and your draft stays.
- Whatever else you write answers the plan. In Plan it plans again with it.

**Gemini**

- Its plan stands there whole too. To have it built, choose Build and send a message.

## What stays refused

- **A removal that Claude Code itself holds to be dangerous is refused,** such as `rm` on a path that may turn out empty. There is no button to allow
  it. The agent hears why and how to write it safely, is told not to look for a way around, and leaves that removal to you.
  ([Why](../decisions/a-dangerous-removal-stays-refused.md))
