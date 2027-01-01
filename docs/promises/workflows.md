# Workflows

What whoever uses the app can count on in a workflow. A change that breaks a line here is a fault, unless the owner asked for it. **1.x**, **2.0** and
**the phone** say where a line holds; without one it holds in all three.

A static workflow is a graph of steps. A dynamic one gives an agent, its orchestrator, a goal. A run is one time that a workflow goes.

## A run goes on

- A run needs no window. It outlives restarts, sleep and lost connections, and goes on for days until it ends or you stop it.
- Nothing caps how many steps, agents, notes or runs there are, how much they hold or how long they take. What a Merge step hands on is the one
  exception, which waits for the owner's word ([plan](../plan.md)).
- One computer at a time works on a run: the one it was started on or for. While that one is off another takes over within a minute or two, servers
  first, with all that was done. You say which may, and every other one may until you do.
- That takes a relay that keeps workflows. Without one they stay on their computer, and move to the relay once it has a place for them.
- The phone never runs one. It shows runs, starts them, answers them and stops them.
- A computer that is off, an account that is signed out, a usage limit and a reply that was cut off never fail a run. It waits, says what for, and
  goes on by itself. Only a step that uses a screen of a computer that is off still fails ([plan](../plan.md)). An agent whose reply was cut off goes
  on in the same chat and is told to look first at what is done already.
- A run keeps the workflow as it was when it began. What you change counts for the runs after it.
- Pause lets the replies that run end and starts nothing more. Stop ends them too, with the commands, for good.
- A step that fails ends the run unless you said otherwise: it can be tried again as often as you say, go on, or lead another way.
- **2.0:** a run that failed goes on from the step that failed.
- What a run did stays, step by step: what each was given, what it gave, how often it was tried and how long it took, until you delete the run.

## A goal is pursued to its end

- A dynamic workflow never just stops. With nothing under way its orchestrator is reminded, again and again, until it says that the goal is reached or
  you stop it.
- What it knows outlives its chat: the plan, the notes, the questions and every agent's result. After three replies in a row that failed, or on
  another computer, a new session goes on from there and does not begin anew.
- You can write to the orchestrator at any time, and it takes that as your instructions. Your notes reach it too, also where another run started the
  workflow and its chat is only for you to read.
- It may read every chat of yours and write to any that is not its own.

## What starts one by itself

- A run begins when you press Run or an agent starts one, and by the triggers you set: a time, a chat, another workflow, a web call, a computer, a
  limit that is back, or something new in a list that a command prints.
- **Nothing of before counts.** What a trigger sees as it begins to watch starts no run, so neither a restart nor a new trigger plays the past again.
- One event starts one run, however many of your computers see it.
- The computer a workflow runs on looks for what starts it. While that one is off, those you named do, and where you named none only a server. A time
  that passed while none of them was on is made up for once, for the last one alone and only within a day. Times stay on the clock of the time zone
  they were set in.
- **One switch stops all of it** without losing anything, and each trigger can keep to days and hours. You and your agents can start a run by hand all
  the while. What came meanwhile starts nothing later, but for a list, which is looked at again at once and so finds what changed, and for what
  already waited its turn.
- While the last run of a trigger still goes on, another event begins one beside it. You can have it begin none instead, or wait until that run has
  ended, in order. For a list this goes by each entry.
- A chat that a workflow or another chat's agent started, and in **2.0** one that answers such an agent, sets off no chat trigger unless you ask for
  that. A workflow sets off itself only where its trigger names it: in **2.0** what its own runs had a chat do never does.
- **A list** is only remembered at its first look, unless you want runs for what stands there already. After that each entry that is new or changed
  starts one run. A look that failed forgets nothing, and what changed while the computer was off is found at the next one.

**Web calls** need a relay.

- Whoever does not have the whole address is refused. With a new address the old one is refused at once.
- With a signing secret only calls signed with it start a run. A delivery that is sent again starts none where its sender names it, as GitHub, GitLab,
  Gitea and Linear do. Any other call starts one each time.
- A run never gets a call's signature, tokens, cookies or the address it came from.
- While the workflow is off, or outside its hours, the caller is told why it was refused.

## Which account

- A step that names an account keeps to it and waits for it. One that names none takes the least used account that can answer.
- With accounts balanced, it never takes one that you left out of that, but waits and says for which. Only where you left out all of them do all take
  part.
- The chat of a step that names no account goes on with another account once its own is signed out, gone or at a limit, and the run says so.
- An orchestrator chooses the accounts, computers and models of its agents by itself.
- An orchestrator at its limit goes on with another account of the same agent, **also where you chose its account**. Without one it waits for the
  reset.

## What it asks and tells you

- What a run asks and what its agents ask reaches you once on each device, under the workflow's name, and is answered in the run, wherever you are. A
  device that was off for more than ten minutes shows it in the run alone.
- An approval is given by its button alone. Skipping it is a no.
- A dynamic workflow goes on with everything else while a question waits.
- A run you started tells you how it ended. One that a trigger started tells you what it asks, what a Notify step says and that it failed, never only
  that it ended.
- A static run that an agent started, and any run that another run started, tells you only what it asks. A run hears how the one it started ended. An
  agent hears it only while it waits for it: nothing wakes its chat for that, so it is told to wait and to tell you. A dynamic workflow that an agent
  started tells you its end too.
- A run on screen raises no alert on that computer. Your phone and your other computers alert all the same.

## Its chats

- Every chat a run starts is the run's: in none of your lists, in no count, without an alert of its own, for you to read and not to write in. You
  reach it from the run.
- That holds also for a chat that a step keeps over many runs, which remembers what it did there before.
- Two stay yours to write in, though they stand in no list either: the one that makes a static workflow, and that of the orchestrator which leads a
  dynamic one now.
- A chat of yours becomes a workflow with all its messages, a Claude or a Codex one. To pursue a goal it has to run on the computer you are at.
- A chat of yours that a dynamic workflow writes to stays yours, in its place and with its alerts. What a workflow writes in a chat is marked as its
  words, never as yours.
- Deleting a run asks first, and takes its chats along unless you keep them. A run that was deleted never comes back.
- Deleting a workflow keeps its runs and their chats, and takes the chat that makes it along unless you keep that, also where it was a chat of yours
  before.

## Changing a workflow

- What you change is saved by itself. What its agent or another device changed at the same time is kept beside it, and where both changed the same,
  yours stands.
- An agent that says which version it read cannot save over a newer one: it has to read again first. One that leaves it out writes over what you
  changed meanwhile ([plan](../plan.md)), which Undo brings back in **2.0**.
- What keeps a workflow from running is named before you run it.
- **2.0:** whatever changed the graph can be undone, also what the agent changed.
- **2.0:** a step can be tried alone with what the steps before it gave last time. It then does for real what it does.
- A new workflow begins with Claude at its highest reasoning, and from then on with the agent you chose last for one. Each device remembers that,
  apart from new chats.

## What a step does without asking

- An agent and a command of a workflow have the whole computer, as any chat has, and nobody approves what they do. Put a Confirm step before what must
  not happen by itself.
- **What a run read never becomes a command.** A script runs as you wrote it, and gets values only as variables, so the title of a pull request or a
  web call cannot add to it.
- A command has no time limit unless you give it one, waits its turn beside measurements and builds as a chat's do, and ends with everything it
  started once its run is stopped.

## The ready-made review of pull requests

- It posts nothing to GitHub before you approve that very review, and posts it for the commit it read.
- It keeps one chat for each pull request, and looks at a change once the last review of it is over.
- It looks from Monday to Friday, 8:00 to 20:00, until you change that. It begins with those that wait already.
- It goes by the login of GitHub's own `gh` on the computer you choose. The app sees none of it.

## What your agents can do with them

- Every Claude and Codex chat can make, change, start, pause and stop workflows by itself. A Gemini chat cannot.
- An agent that needs what a run came to waits for it without costing anything, for as long as it takes. Your message ends that wait at once.
- Claude Code's own `/workflows` are something else and work as in Claude Code.
