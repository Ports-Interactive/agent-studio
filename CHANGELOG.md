# Changelog

Notable changes in each Agent Studio release, newest first. Settings → About shows this list, and
each GitHub release uses its section as release notes. `npm run release:version` adds the new
version's section from the commit subjects since the previous release; edit it before committing.
See [making a release](docs/standards/releases.md#the-steps).

## 2.0.6 - 2027-01-01

The seventh beta of 2.0, and the first for Macs as well. The Mac's package comes an hour or more after
the one for Windows.

### Added

- 2.0 for Macs, with Apple's processors and with Intel's, from macOS 11 on, tried on 15, 26 and 27.
  Choose Beta in Settings → App updates, and it takes the place of 1.x with your chats and settings. It
  has no meters of the Mac's processor and memory yet
- Tests show as they come in, a square for each, and red at once where one failed, with its name and
  why: those of Cargo, Vitest, Jest, Mocha, Playwright, Node and more
- An agent can write to any chat of yours, also to one at rest, in History or on another computer: asked
  to have your chats go on, it does. What it needs to know itself comes back to it. It can search your
  chats by name and folder, and read what each came to
- An arrow before the tabs goes back to what the tab showed before, and so do Alt ← and the button at
  the side of a mouse. Each tab has a way back of its own, and a right click lists all of it
- Wherever a limit shows, it says how far it is off what is expected by now, such as 6% over or 23%
  under, with that distance in color on its bar, on the phone as well
- Usage → Time shows whether your chats take more or less time: the average chat over the weeks by what
  its time went to, beside the period before, and what made the difference

### Changed

- The app is green: it begins with Leaf, one clear green in the place of the lime, on the phone as well.
  A theme you chose stays, and Customize has the colors of before as Lime
- What runs is blue until it is done, and green then: tests, builds, checks, the steps of a plan and of a
  workflow. What failed is red at once
- The app has a new mark, a green kite over two white wings
- Customize is a page of Settings, with nothing to enter or to end: the parts of the window stand where
  your chats do, and the choices where the side panel does
- The square under the pointer on the window's own buttons is slightly larger
- A server's app waits for its update until no reply runs there, once the server has the new updater

### Fixed

- Scrolling stays smooth while the computer is full of other work
- An update on Windows no longer stops at "Error opening file for writing" where the app takes a while to
  close. If you have opened it again meanwhile, the installer asks before it closes it
- A change in a chat sends your other devices what changed, where it sent the whole chat each time, and
  the phone no longer loads a chat anew with each step of its reply. A relay starts in seconds and takes
  far less memory
- A queued message goes once, also where the phone was locked right after, and one you took back stays
  taken back
- A queued message runs with the model and account you saw as you wrote it
- A reply on another computer goes on while the relay restarts, where it showed as ended
- On a Mac the relay's key is entered once: the app is on its relay again at each start, and phones
  reach it
- On a Mac agents find the programs you installed, such as Homebrew's
- Builds and tests that slipped past the limit for heavy work wait for their place, in WSL above all
- A chat that stopped at a limit of 30 days, as Codex has without a subscription, goes on once that
  resets
- Compare starts each run on the computer it shows
- Escape right after a click in a page that fills the window closes only what is open in that page
- The lines of a workflow turn their corners round again
- Retry on the phone no longer turns Persistent mode on
- Each page of Settings can be reached in a narrow window, and Chats opens the list at its full width
  while the sidebar is hidden

## 2.0.5 - 2026-12-31

The sixth beta of 2.0, for Windows alone.

### Added

- What chats run no longer takes the computer from you: it runs below your own programs, so many builds,
  tests and checks at once and no more, and nothing heavy starts while little memory is free. Settings →
  This computer changes both numbers, a chat whose work waits says so, and Run it now starts one at once
- New chats can begin in a worktree that is already built, turned on for each project under Settings →
  This computer → Worktrees. Clean up there shows which worktrees of finished chats can go and what that
  frees, and from your first yes on they go a day after their last use. None goes while a chat or a
  program works in it, or while it holds work that is nowhere else
- A chat's row says how it stands in the ways you pick, on the phone as well: from the start a light
  passes over the name of one at work, and one that ended or asks has a tag with its time, a mark on
  its icon and a strip of light at the edge, quieter once you read it
- Customize fills the window: what you change stands in the middle, over made-up chats, and can be
  moved and zoomed as a map. Templates stand beside the choices, and you can keep your own
- A sub-agent opens like a chat, in its chat's place, and you can write to it while it works. A line
  above says whose it is, and a small sign tells sub-agents and sub-chats apart. One that runs on Haiku
  often leaves what you write aside, since it doubts that it comes from you
- Context, beside the chat in Memory's place, shows how full the chat's context was over time and what
  filled it. The line at which it compacts can be dragged, and it shows what Compact now would leave
- A chat that a restart, a crash or a quit cut off waits for you, and goes on from there with Continue,
  one or all, on the phone as well
- A memory opened in a chat has its full path, to select and copy

### Changed

- Deleting a chat stops its reply first, and asks once more where its worktree holds more than the
  question said
- A new chat in a worktree shows as soon as it is sent, and its first reply makes the worktree
- Templates stands beside + in the message box from the start
- History has no search field any more: Ctrl K finds the chats there
- The app's icon is amber for a reply that failed as well, until you saw it

### Fixed

- Scrolling keeps the pace of your display while other chats work
- The app shows its window also when it is started right after it was ended by force
- A measurement that waits for another chat's long work no longer holds all other chats back for hours
- What chats waited for stays in the history, also where two waits end at the same moment
- A program that takes its time to close is no longer said to be one that could not be ended
- Files can be dropped anywhere on a chat, its message box as well, on a new chat and on the first
  message of a workflow, and it shows where they go
- A file that is saved never takes the place of another that comes at the same moment
- A video pressed before it is there plays also after the window was built again under an open dialog
- A video or a sound that was over plays from its beginning at the first press, also once its chat was
  out of sight
- A page opened as large as the window is no longer blank, and Escape closes it wherever the keyboard is
- A worktree stays while a reply works in it, and a second chat on its branch starts there at once
- What is typed in the last moment before the app ends is saved, and no CLI of a reply is left behind
- A key given back in Customize does again what the app has it for, and one pressed there for a choice
  does nothing else
- The chat of a workflow is as wide as its panel, where Send lay out of the window
- A press on what stands in the head of a chat no longer moves the window
- A long path shows whole in Choose a folder, and a folder pressed twice there opens once
- What another device changes during a computer's first sync shows at once, not minutes later

## 2.0.4 - 2026-12-28

The fifth beta of 2.0, for Windows alone.

### Added

- Context, a new tab of Usage, has every CLAUDE.md, AGENTS.md, rule, skill and memory of a computer in
  one place: what a chat of each project starts with, how large each file is and how many chats used
  it. Files can be edited, moved, turned off, deleted and brought back there, and an agent can look
  into them and propose changes, which are made only once you say so
- A line under a reply names the skills it used and the memories it wrote. Memory, a new tab beside the
  chat, lists those it read too, and what its model was given
- Settings → About has the app's own updates beside the version, with the channel, Check and Restart.
  The updates of the CLIs stay on This computer
- Messages with other chats, beside the chat, lists those that came as well as those that were sent,
  each with a mark of its own, and what agents write with Claude Code's own SendMessage

### Changed

- As a reply ends, its answer shows from where it begins, on the phone as well
- What you send comes into view quickly, and all else as slowly as before
- A chat's row is grey while it works and white once it is your turn, on the phone as well. Customize
  has how grey it gets
- The app's icon counts every chat that waits for you again: amber while one waits for your answer, blue
  while one was never read, dark once you have read them all
- Now keeps the chats you have read, under Read, until they go to History
- The tabs above are as wide as one another, and scroll once they have no room
- Send stands at the end of a question, and Decide yourself at its beginning
- The window's own buttons are as wide as Windows has them, with a rounded square under the pointer
- The snoozed chats of History stand on the same ground as the ones that are back in Chats

### Fixed

- A chat that follows its end is there as you come back to it, and no longer scrolls there before your
  eyes
- An open artifact loads again whichever chat changes it, and one you closed opens again as the reply
  changes it or makes another
- The sidebar closes up right away as something leaves it, where holes stayed for minutes
- Scrollbars stay as the pointer goes to them, and the edges you drag no longer lie over them
- How long something took keeps its room beside a long name
- A chat keeps its steps while it waits, whichever of its replies made them
- A compaction leaves the last reply its time
- Two messages that reach a chat at once both show, each with its answer
- Stop goes to the reply that runs, also while the one before it is still being saved
- The line beside a reply's work goes along all of its answer, and a reply that waits shows its last
  sentence
- The middle button opens a chat in a tab of its own from a sidebar that scrolls

## 2.0.3 - 2026-12-27

The fourth beta of 2.0, for Windows alone.

### Added

- A running command, once opened, shows what it prints as it prints it, and then its whole result,
  however long
- Commands that only read, search, list or ask Git show as that, with the files and lines, and reading
  has a part of its own in the Time report
- An artifact has a size of its own beside its chat, apart from the panel's tabs
- A new chat begins with the branch last chosen in its folder, with Worktree off as well
- History begins with the snoozed chats, which stand by project. A chat shown outside its folder says
  which one it is from
- The CPU, memory and GPU of this computer show in full again, as horizontal bars above the buttons at
  the foot of the sidebar or on their row. Customize has both under Foot of the sidebar

### Changed

- Chats, new chats and pages open in the tab that shows. Ctrl, the middle button and the + beside the
  tabs open another, and Keep open in a tab's menu holds one
- A chat that finished has a blue disc, one that waits a grey dot, and one at work the steps of its
  plan as a ring around its dot
- Folders keep their places in the sidebar whatever their chats do, and what you put away leaves no gap
- The message box is Tall from the start. Customize has the other shapes
- A reply that ended shows no cards of the chats it started. Its history names them, and Work beside
  the chat lists them
- Chats wait less for one another: a build starts once what builds of its kind usually take is free,
  and a chat that waits for several things goes on with whichever comes first

### Fixed

- A chat follows its end whatever you press in it, until you scroll up or open something that takes
  the end out of sight
- The pictures an agent looked at show again, beneath the line that says so
- Rewind and its undoing leave the artifact beside the chat open
- What pulses no longer leaps, and all of it pulses together
- The messages no longer go for a moment between a chat with a panel beside it and one without
- Back to Chats no longer lists a snoozed chat twice, and Undo after Snooze again brings it back
- Search, New chat, the tabs and the window's own buttons show that the pointer is on them
- The parts of the sidebar can be chosen on Customize's drawing

## 2.0.2 - 2026-12-26

The third beta of 2.0, for Windows alone, with a new design. What 2.0.1 does is still there, in fewer
places. Chats, accounts and settings stay as they are, and Settings → Appearance moved to Customize.

### Added

- Customize changes nearly everything, on a drawing of the window or with a picker: looks, colors,
  letters, shapes, what each part shows, what the window does by itself, and its keys. Open it from
  Settings, with Ctrl K or a right click, and undo any of it. Among eight looks are Pixels, Terminal
  and As in 2.0
- Now, on top of the sidebar, shows every chat and workflow at work, what waits and why, and what
  needs you, which you can answer right there
- One search, Ctrl K, finds chats, settings, looks and commands
- Tabs keep several chats open. Customize can take them away
- The pull requests of a chat stand beside it, with their checks, files and comments, and can be
  merged there
- One step of a workflow can be tried alone, and a run plays on the workflow's own graph
- An open chat moves to a worktree from the branch in its head
- One background command, Monitor or sub-agent is stopped alone while its reply goes on, and a build
  that waits its turn can run at once
- Undo edits lets you choose the files, and brings back what was undone
- Settings → Alerts can hold back the alerts of your phones
- Agents read the Time report themselves

### Changed

- A reply's history reads as a story: what the agent thought, searched and changed, with the results
  and lines below each step. It folds once the reply is done
- The sidebar has one row for Chats, History, Screens and Workflows, and each chat one light: needs
  you, works, waits or finished
- One panel beside the chat holds its Work, Changes, Results and Details, artifacts among them, and
  has one width. Sub-chats and sub-agents are listed under Work
- Agent, account, model, reasoning and Fast mode are chosen with the one button by Send
- An answer to a question goes only once you press Send
- The chat moves up slowly as a reply grows, tied to its end
- The number on the app's icon counts the chats that need you, and no longer those that finished
- Workflows arrange themselves, up to hundreds of steps, and a step is set up beside the graph
- Screens and visuals are drawn in the app's own look
- What an agent shows on the way stays where it was sent
- Chats wait less for one another: short builds and tests run on while another chat measures, and a
  server its agent forgot holds nobody up

### Fixed

- The message box no longer jumps as the app starts, and a message sent in the first seconds goes as
  soon as its agent is found
- Comments and reasoning no longer stay blank after a claude.ai artifact beside the chat was closed
- The list of workflows shows at once, which took a minute with thousands of chats
- A chat goes on with the answers of the chats its agent started, which it could miss, and these no
  longer alert you or count by themselves

## 2.0.1 - 2026-12-24

The second beta of 2.0, for Windows alone.

### Fixed

- Chats begun in 1.x go on where they were. 2.0.0 refused every message in them, saying that the
  chat belongs to a different account, computer or folder, and workflows that go on with an earlier
  chat failed the same way. Undo edits works again on their replies as well
- A message that failed before the agent got it reaches the agent with your next one. Until now every
  later message in that chat was refused
- Codex's MCP servers keep their places in Model context, instead of changing them at each reading
- An agent is no longer told that its account stopped sharing this computer's instructions when only
  an MCP server changed

## 2.0.0 - 2026-12-24

The first beta of 2.0, for Windows alone: the app draws its own window, where 1.x shows a web page
in one. Chats, accounts and settings stay as they are. To go back, run the installer of the newest
1.x, which opens on the same chats.

### Added

- Start with Windows, in Settings → Background, off unless chosen
- A digit chooses the option of its number in a question that waits
- Text dragged from another program can be dropped anywhere over a chat

### Changed

- The app itself draws the sidebar, chats, composer, side panels, viewers, Connections, Settings,
  reports and workflows, which look and work as they did. A browser view is left only for web
  content, such as artifacts, visuals, screens, 3D models and videos
- Scrolling, typing and opening chats stay smooth while replies are written
- From the second start on, chats show as soon as the window does, however many there are
- Ctrl+F looks through the open chat alone
- Emoji have flat colors, and a video's full screen fills its card only

## 1.5.11 - 2026-12-24

### Changed

- On the Beta channel, a Mac or Linux copy goes on with the stable releases while the newest beta is
  for Windows alone

### Fixed

- A change made while chats sync is no longer lost when it cannot be saved at once, as on a full
  disk
- With several devices, a queued message no longer goes missing, and one already sent no longer
  comes back to the queue
- Undo rewind brings back the Work history of the replies as well when the chat changed in between,
  such as by moving it to History
- Retry says so when the message it should answer could not be saved, instead of having the agent
  answer its own last reply
- A Codex agent in Persistent mode alerts you on the computer, not only on your phone, when it tells
  you something while it works on

## 1.5.10 - 2026-12-21

### Added

- Agents start chats of their own, on any agent, account, model, computer or folder, shown as
  sub-chats under the chat that started them, and hear everything those chats write for them.
  Settings → Appearance chooses which sub-chats lie under sidebar rows, and they fold away with a
  chevron
- What works for a chat or a workflow lies under its row in the sidebar, and the Workflow tab counts
  the runs chats start in the background
- Agents pause, resume and stop workflows themselves, instead of asking you to press the buttons
- A draft's images show on every device, and stay attached when the app closes and opens again

### Changed

- The app itself, rather than its window, now saves the chats, syncs them with the relay, records
  each reply, sends your messages and the queued ones, goes on after usage limits, answers your
  other devices and runs workflows, so all of it carries on while the window is hidden, reloads or
  is rebuilt
- This device's settings are kept in the app's data folder, so a fresh WebView2 profile loses none
- A server runs without a window, a webview or a display
- A /compact reply is one quiet row, and the context meter shows what a compaction left

### Fixed

- An image opened while a chat replies no longer freezes the window
- A reply goes on showing its work after its window is built again, where a long Codex reply could
  show the same two running rows for hours
- A long line of code or a wide table in a reply being written scrolls in its own box instead of
  widening the whole reply
- New chats keep the model and reasoning you last chose, not those of chats you opened since
- A workflow run's chats no longer show among yours after the window loads again
- A native Claude workflow's agents at work read Running instead of Unknown
- A call Claude Code holds back says it waits, and counts only its own time
- A tap on an iPhone with iOS 27 chooses from a dropdown again

## 1.5.9 - 2026-12-17

### Added

- Model context warns about instruction files large enough to fill a model's context, or that an
  agent reads only part of: its toolbar button carries a dot until you dismiss the warning, and a
  file an agent cuts keeps it red and listed until it fits

### Changed

- An internal error ends only the reply or the window's request it happened in, which then shows
  what failed and where, instead of closing the app with every chat's reply. Each one is kept in
  the diagnostics folder
- Agent Studio's guidance to chat agents is less than half as long: it says when to use each of its
  tools and leaves how to the tools' own descriptions

### Fixed

- The app no longer closes when a chat's background work, such as a Monitor or a command left
  running, ends after its reply did, or when another chat writes to it then
## 1.5.8 - 2026-12-16

### Added

- The sidebar shows this computer's CPU, memory and GPU, with Agent Studio's part apart from
  everything else, as three level meters among its footer's buttons; Settings → Appearance can give
  them a row of their own, leave a button alone or hide them. A press opens who uses what: each
  chat, the app, your programs, the system, WSL, sessions outside Agent Studio and each GPU
- Codex chats catch up with Codex's own app: /goal and /review, Implement this plan? on a finished
  plan, the pictures its image generation draws, the model it routed a reply to, commands it leaves
  running under Background work, and a context meter that counts to where Codex compacts
- Codex's Persistent mode, the last stop of the Reasoning slider for a model that offers it: the
  agent works on by itself for hours or days, tells you what it finds, asks without waiting and
  rests between its checks, and what you send reaches it at once
- Settings has workspace-wide Codex chat instructions beside Claude's, and a separate Codex profile
  that shares this computer's context uses its config.toml, AGENTS.md, skills, rules and hooks
  while keeping its own login, threads and memories
- A turn a chat's CLI begins by itself, for a Monitor's event or a background command's end, shows
  as a reply under a line naming what began it
- The sub-agent panel shows the model each sub-agent runs and its reasoning effort

### Changed

- A chat's row in the sidebar shows one icon for what it does or waits for, and once a wait ends
  it shows what the chat has under way, a build, tests, a game or a merge train, as its running
  reply does
- A chat stopped at its usage limit shows how much of the wait is left, in its row and on its card,
  and no pending count counts it until it goes on or waits for you
- A chat compacting its context says so in muted grey rather than in the colour of a reply at work

### Fixed

- What a chat runs through Git Bash, its browser tests included, counts as that chat's work and
  programs instead of yours
- A Codex chat waits for the computer as a Claude chat does, and a chat that works on rather than
  waits hears that its window opened, its turn came or a slot was kept for it, instead of holding
  other chats up without knowing
- A chat's game or test run keeps its memory set aside for as long as it runs, and a build lets go
  of its own sooner
- Gemini no longer opens Google sign-in pages by itself or flashes a console window, and its CLI
  updates from Settings like Claude Code and Codex, saying once why an update failed
- Idle compaction no longer compacts a chat whose CLI is still at work in a turn of its own
- A reply its computer interrupted no longer comes back as running from another device's old copy
- A sub-agent started by another sub-agent shows its report as its result
- The wire a message between chats travels draws as one line again on a busy computer

## 1.5.7 - 2026-12-14

### Added

- A second Gemini account can be added on Windows with Add account in Connections, and signs in to
  Antigravity on its own. It is used only while Antigravity keeps its login apart from the
  computer's own, so an Antigravity update that stopped doing so can never run it on, or sign it
  in over, that login

### Fixed

- Scrolling away right after sending a message, as find in page does, no longer takes you back to
  the end when the reply adds a line in that same moment

## 1.5.6 - 2026-12-10

### Added

- Unsent drafts show on every device: what you write on a computer and do not send, in a chat or a
  new one, shows in the Viewer, and what you write on a phone shows on the computer. Sending or
  discarding a draft removes it everywhere, and when two devices wrote before hearing of each
  other, both texts stay. Attached images stay on the device they were added on
- Gemini chats take images, show how much context they use, count in the Cost report with a color of
  their own, and show the files, comparisons and visuals they make, in WSL too
- Gemini chats can be steered while they reply, ask you their questions in the chat, and have Plan
  mode, which shows the plan for your review
- A Gemini chat goes on in the same Antigravity session from one reply to the next, instead of
  starting each one from the saved messages
- A Gemini reply stopped at a usage limit shows the limit card, and its chat goes on by itself once
  the limit resets

### Changed

- Gemini chats need a current Antigravity CLI, which they now talk to over its Agent Client
  Protocol. They were checked with 1.5.28

### Fixed

- A new Gemini chat no longer fails on a model your plan leaves out: it starts on CLI default, and
  the model list shows only what your plan includes
- When a WSL distribution stops answering, a reply says so after 10 seconds and ends after two
  minutes with the command that restarts it, and Stop works meanwhile. It stayed at Responding
  for good
- Rewinding a chat closes its claude.ai artifact at once, so one you open again right away stays
  open

## 1.5.5 - 2026-12-10

### Added

- A frozen window no longer has to be quit, which stopped its replies. When its picture stops
  changing for a minute while you use the computer, the app builds the window again by itself, and
  Reload window in the tray menu, or Ctrl+R while the window is in front, builds it again at once.
  Running replies go on, your draft is saved first when the window still can, and the chat you had
  open opens again. Ctrl+R stays every other app's while another window is in front
- The app records the window's last ten minutes in its diagnostics when it quits or the window is
  built again: whether it drew, how busy it was and whether clicks and keys reached it
- Gemini 4 Neon, Carbon, Hydrogen and Argon have model prints of their own

### Fixed

- A chat with many pictures opens at once: each picture loads as it comes near the view, instead of
  every one being read as the chat opens
- Gemini 4 Neon and Hydrogen offer Extra high reasoning, as Antigravity lists it

## 1.5.4 - 2026-12-09

### Fixed

- The Viewer on a phone no longer closes with "A problem repeatedly occurred" as it starts. It held
  every chat more than once, with the source of the pages replies showed, which a chat with pictures
  inside its pages made too much for iOS. It now takes about half the memory, reads a page's source
  only with the chat that shows it, and its first start after this update reads the server's chats
  once, keeping the phone's own settings
- A claude.ai artifact whose pane is slow or fails to start no longer leaves an empty window over the
  page that its panel cannot close, nor holds the window and its other panes meanwhile

## 1.5.3 - 2026-12-08

### Fixed

- A reply no longer ends before its agent has read the report of a background sub-agent that
  finished while the last message was being written. A workflow's agent step could end as completed
  there, with the text it was waiting with as its output and the rest of its work undone
- Stop also ends the turn Claude starts for such a report, in which the agent went on working unseen

## 1.5.2 - 2026-12-08

### Changed

- On a phone, an open chat's composer rests as one line while you are not writing, which leaves the
  conversation more room. The send button and small usage bars stay, and a tap on the line opens it
- On a phone, the open composer takes two lines: your message starts at one and grows as you write,
  and the tools, model, reasoning and send button share the other
- A chat whose Claude Monitor still runs has not finished: its alert, chime, green dot and place in
  the badges come once the Monitor's work is over. Questions and failed replies still alert at once
- Start on the least used account goes by what is left of each account's week, weighed by how much
  of its 5-hour limit is free. An account whose week resets within a day comes first while it has
  room

## 1.5.1 - 2026-12-08

### Changed

- Agent Studio takes far less memory and opens sooner when you have many chats: the window holds
  the tool calls and file edits of the chats you use, and reads those of the others from their
  files as you open them
- Each chat is saved to a file of its own, so a save writes only the chats that changed, where it
  wrote them all. Your chats move to these files as 1.5.1 starts, and earlier versions cannot open
  them afterwards
- The window stays smooth while replies run: spinners, the sidebar's moving icons and the estimate
  of how much of a limit each chat used no longer keep it busy
- Messages start sooner, and starting the app takes less memory
- The relay saves only the chats that changed, so phones and other computers no longer wait for
  seconds whenever a device sends it one

### Fixed

- A computer connected for the first time takes in every chat, however many there are. It failed
  with more than 512 MB of them
- The sidebar keeps marking a chat whose agent starts its Monitor again between replies, and the
  chat's latest reply lists all the background work the chat still runs
- The envelope of a message between chats always leaves the sidebar, and a chat that only waits for
  background work reads its messages at once
- Compare and worktree chats say at once when their worktrees do not fit on the disk, and Settings →
  Worktrees can keep worktrees on another disk
- A right-click on an image in the file viewer or a comparison offers Copy image
- Pictures and 3D models move with a drag also while text is selected across them

## 1.5.0 - 2026-12-07

Agent Studio 1.5 lets you make its interface your own, starts chats on a branch or in a worktree,
and shows what your accounts, models and chats use.

### Added

- Make the interface your own in Settings → Appearance: pick a theme or edit every color of one of
  your own, and choose the fonts and text sizes of the interface, chats and code, line spacing,
  chat width, corners and the window's zoom. Each device keeps its own look
- Start a new chat in a git repository on another branch, or in a git worktree of its own, with
  Branch in the composer. The worktree stays until you delete its chat
- See what each account and model costs, and when, in the Cost report, from the chart button in the
  sidebar's footer or /costs: estimated dollars or points of each usage limit, by hour, day, week
  and weekday
- See about how much of each usage limit every chat and reply used: beside the reply's time, in the
  usage panel, and hatched over the composer's bars
- Watch agents at work in the sidebar: a message from one chat to another travels as a line to an
  envelope on its reader's row, and a chat's row shows when it compacts its context. Settings →
  Appearance turns the motion off
- Artifacts open by themselves beside their chat as a reply makes or changes them, without taking
  the keyboard. One you close stays closed until you write again
- Have idle Claude chats compacted just before their prompt cache expires, so going on costs less:
  choose from which context size in Settings → Idle compaction. The usage panel shows until when a
  chat's cache lasts
- Choose the auto-compaction size new Claude and Codex chats start with in Settings →
  Auto-compaction, and change a Codex chat's own in its usage panel
- Get versions before everyone else does: choose Beta in Settings → App updates, for each device on
  its own

### Changed

- Model and Reasoning sit beside the send button, and the composer's other tools but Build/Plan are
  icons, named on hover
- The send button stops a running reply while you have written nothing, in place of a Stop button
  of its own, and the Steer now button is called Steer
- Small builds, such as `cargo build`, and Unreal builds no longer hold each other back: a small one
  asks only for the memory such builds took in its repository before
- A chat's marks in the sidebar come before the count of its plan's steps
- Updates come from the repository's new address, Ports-Interactive/agent-studio

### Fixed

- Codex in a WSL distribution shows its usage limits and offers all its models
- A message one Claude chat sends another shows in the chat that reads it, and a chat whose reply
  had ended answers it in a new reply, where that answer went unseen
- Claude replies show only their own cost, where some repeated what their chat had cost before.
  Replies saved that way show their own part too
- A chat scrolled to its end stays there and follows its reply, also on a scaled display, when a
  phone is turned, and when you leave the chat and come back
- Manage account can rename an account on one computer alone, and names the other computers a new
  name reaches
- Import chats takes the Claude app's WSL chats whatever the case of their distribution's name, and
  keeps their titles and accounts
- Enter on One at a time, in Compare, no longer sends the message being written

## 1.4.8 - 2026-12-06

### Changed

- Open on a snoozed chat's card keeps the card, marked as the open chat, and leaves the sidebar on
  Active, as Open on a Limit reset card now does too

### Fixed

- Pages a Claude chat publishes on claude.ai show their cards again: since Claude Code 2.1.337 some
  accounts publish with the claude-artifacts tools in place of the Artifact tool, and a card keeps
  its page's title when an update to the page names none
- A Claude chat's context meter counts against the window Claude Code compacts it in, 400K of a 1M
  model's since Claude Code 2.1.334: its room, statuses and advice run to the 367K where Claude
  compacts, so a chat about to compact no longer reads Room available
- A message queued behind a running reply shows on every device, the phone included, and the
  computer running the chat sends it when the reply ends, whichever device queued it

## 1.4.7 - 2026-12-05

### Added

- Chats a usage limit stopped that you move to History or snooze wait for you under Limit reset
  atop the Active tab once the limit resets, to continue or dismiss
- While a measurement's reservation holds other chats and its window has not opened, its
  `pc_wait` returns every ten minutes with what the window still waits for, so its agent waits
  again or releases

### Changed

- Shut down when chats finish waits only for a usage limit that resets within five hours

### Fixed

- A WSL distribution that stops answering no longer keeps a reservation's window closed while
  every other chat waits: Agent Studio reads how busy WSL's virtual machine is on this computer,
  judges the work inside WSL by it, and `pc_status` names the distribution
- A chat waiting to go on after a usage limit stays in Active when the app starts, so only your own
  Move to history or Snooze puts it in History

## 1.4.6 - 2026-12-03

### Added

- A workflow's settings can switch its Automatic runs off, pausing all its triggers while Run still
  starts it by hand
- Each trigger can keep to days and hours of its own: Review requests looks Monday to Friday, 08:00
  to 20:00
- Workflows take part in reservations: their commands, Watch looks and Screen action steps wait at
  the computer's gate and say for what, their chats keep worktree claims and turns between replies,
  and the Reservations window names them

### Changed

- A run a trigger or schedule started no longer alerts just because it ended, so Review requests
  stops announcing Nothing to post, while its questions, Notify steps and failures still alert

### Fixed

- A chat a workflow step keeps moves to another account when its own needs sign-in or reached a
  limit
- Usage shows each account's last reading at once while the app reads it again, and Overall usage
  changes once a round rather than with each reading
- Snoozed chats come before the workflows that run now in the Active tab

## 1.4.5 - 2026-12-01

### Changed

- Every chat a workflow starts stays with its workflow and never shows among your chats: Review
  requests keeps each pull request's chat under it, and the Agent step's Show in your chats is gone
- A run a chat starts, such as one that gives an agent another account's model, works in the
  background like a sub-agent: its end raises no alert, chime or phone push and it counts on no
  badge, while what it asks you still alerts

### Fixed

- The app's icon counts the same pending chats as the sidebar, so a finished workflow's chats no
  longer stay on it
- A Watch trigger whose command lists a single item reads it, and an event whose run could not be
  saved starts again at the next look instead of being lost
- Watch triggers keep what they saw across restarts, and a workflow's page says when they cannot
- Workflows keep to the accounts Settings keeps for balancing, waiting for one of them rather than
  taking another, and Review requests posts each review against the commit its draft covers

## 1.4.4 - 2026-11-28

### Added

- A chat waiting on the computer shows a card in place of its `pc_wait` row saying why it waits,
  on whose work and what it waits to run, and the Reservations window shows each thing waited for
  as a card of who holds it, what that holder waits on and who waits for it
- `pc_land` lands the branch of the worktree a chat works in, one its session entered included,
  even when the chat began in the repository's main checkout, and takes a `path` to name another
  checkout or worktree

### Changed

- Weekly pace is counted by day, so a night without use costs nothing, and Start on the least used
  account gives a new chat to the account with the most left for each day until its reset
- A chat holding a repository's landing turn commits, fetches, merges and pushes while another chat
  measures the computer, so a landing no longer waits out a measurement for a push of seconds;
  another chat refused one of those steps hears that the turn lets them run
- An `if` whose condition and blocks only read, such as `git status; if ($?) { git log -1 }`, runs
  while a measurement holds the computer, as other light commands do
- A reply that took over one waiting for its background work lists that work's commands and
  monitors still running under its own Background work, and the reply that started them lists none

### Fixed

- A chat that starts a workflow run can wait for its result: `workflow_status` with `wait: true`
  answers once the run ends, so its reply no longer simply ends while the run goes on
- After a restart, a desktop that reaches its relay later shows the relay's workflows instead of an
  empty list

## 1.4.3 - 2026-11-27

### Added

- Merge trains: in a repository that says how (`.agent-studio/train.json`), chats land their
  branches with `pc_land`, and Agent Studio lands those queued together, a few at a time, with one
  merge, one pipeline and one push by the repository's own script, leaving out a branch that
  conflicts or breaks it and telling its chat why; `pc_status`, the Reservations window and each
  chat's card show the trains and their branches
- A measurement of GPU work alone (`pc_reserve` with `scope: "gpu"`) holds only games, editors and
  browser tests, and other chats' builds and headless tests run on beside it

### Changed

- A game or test run asks for the memory runs of its kind took lately instead of 8 GB each time, so
  a short test run no longer waits minutes for room it never uses
- A build that would start with a single compiler waits up to three minutes for room for two while
  other chats' work holds memory, then starts with what there is
- Every wait for a build slot or for room is kept in the reservations history, with why it waited
- Loops and filters that only read files, and variables set from reading commands, run while a
  measurement holds the computer, as other light commands do

## 1.4.2 - 2026-11-26

### Added

- Workflows follow things up over many runs: a Watch trigger starts a run for each new or changed
  item a command lists, a Command step runs a script, an Agent step can keep one chat per value,
  triggers can skip or wait while an earlier run goes on, webhooks can check a signing secret, and
  a Review requests workflow follows up the pull requests waiting for you, a chat for each
- The sidebar always shows the reservations gauge, and each chat's row marks it reserving the
  computer, waiting (for the computer, a build slot, room for a run or its turn) or holding a
  landing turn; a waiting chat's reply shows a card saying what it waits for and behind whom
- Builds, games and test runs keep the memory they started with, so work started after them leaves
  them room, and a build script can size its compilers to it
- A chat's turn at a repository's landing waits a few minutes after its reply ends for its next
  reply, so a message you send no longer costs it its place in line; closing the chat lets go of
  the turn, and of what its work held, such as a worktree it claimed, at once
- A turn whose holder's build or run uses no CPU for ten minutes tells that chat it may have
  stalled, and after twenty goes to the next chat in line; the Reservations window marks it
- Agents run their whole pipeline before taking a repository's landing turn, and while they hold it
  only fetch again, and merge and check what came if the main branch moved

### Fixed

- The Reservations window and the Time report open again after a click outside closed them
- A chat in line for its turn no longer counts as held by a measurement running meanwhile, and a
  build script's dry run no longer waits for a build slot
- A reply waiting for its background work no longer ends early, at a monitor's event or when
  several reports arrive together

## 1.4.1 - 2026-11-25

### Added

- See which model your next message goes to while you write: its print and version sit beside the
  send button, as tall as it, and the Model picker above still chooses it
- Group your screens: the Screens tab files them in groups, and groups inside groups, as a tree
  under each computer, and you move them by dragging or from their menu
- Chats' builds take turns when the computer runs short of memory or many already run, and chats
  merge and push a repository's main branch one at a time
- A measurement waits a few minutes for a quiet moment before it holds other chats (Settings →
  Reservations sets how long), also holds their MCP tool calls, such as an editor driven through
  MCP, and its report says whether anything else heavy ran beside it, and whose
- Claude chats may run a command for up to 30 minutes in the foreground, and start longer work in
  the background while they go on with other things

### Changed

- A chat's model and account mark in the sidebar is slightly smaller, and the green dot of a chat
  whose reply finished is slightly bigger
- The panels under a reply, its time, usage, Files edited and the rest, are as wide as the reply
  and line up

### Fixed

- A measurement no longer waits for other chats' work that sits idle, such as a watcher between
  its checks, which could keep every chat waiting for hours; idle work that wakes while it
  measures is reported, in WSL too
- A chat acting on its own between replies, as when a background job it started finishes, no
  longer has its commands refused or its tool calls left waiting for good

## 1.4.0 - 2026-11-25

### Added

- Reserve the computer for a performance measurement: a chat that benchmarks, profiles or times
  something reserves it, and other chats' commands wait until it releases it, except light ones
  such as git status, ls and rg. The measurement starts once the work in progress finishes, and
  its report tells what kept it waiting, what ran meanwhile, how busy the computer was and how
  long other chats waited. Claude chats, and Codex chats on Windows and in WSL, take part
- Chats coordinate a measurement by themselves: they message each other, the measuring chat asks
  a chat to hand over what it still holds, such as an editor, and stops what idle chats left
  running, and on Windows the processes those programs start while it measures wait until it
  ends. You are asked only about programs you started yourself
- See the computer's reservations in the Reservations window, from the gauge in the sidebar's
  footer or /reservations: the ones now, and every measurement this computer kept, with what
  each waited for
- Compare models on one task: Compare, beside a new chat's Build/Plan, sends the task as several
  runs side by side, with different models, reasoning levels or the same one repeated, each in a
  git worktree of its own. Pick a run and apply its changes to your folder
- See where a reply's time went: its timing panel splits the time between the model, commands,
  tools, sub-agents and waiting, and Time report, in the chat's toolbar or /time, opens a window
  with a timeline, the plan's steps, the sub-agents and the longest calls, for one response or
  the whole chat
- See each chat's model and account at a glance: its row in the sidebar starts with the model's
  print framed in the account's color, and the green dot of a reply that finished out of sight
  ends the row

## 1.3.5 - 2026-11-23

### Fixed

- Open sign-in for a Claude account no longer keeps loading without opening anything. Claude
  Code 2.1.330 shows its sign-in page in a new form the app did not read, so an account in WSL
  never got its page and one on Windows ended with an error after signing in. A sign-in page
  shown in a form the app cannot read now ends the sign-in at once with a message

## 1.3.4 - 2026-11-20

### Fixed

- A server that installs releases by itself no longer goes back to the earlier release because
  the new relay was still starting: a relay reading a large workspace on a slow day took longer
  than the 30 seconds it was given, which rolled back 1.3.2 and 1.3.3. The updater now waits
  while the relay's process runs and works, and ends it only when it stopped or neither answers
  nor works for two minutes
- That updater first starts the new relay on a copy of the data, without network, and a release
  that cannot read it never stops the running relay
- It puts a data backup back only when the backup is the archive it made, checked file by file,
  and otherwise leaves the data as it is
- An update interrupted in the middle, by a restart or a power loss, goes on from the step it
  had reached at the next check, and a check that hangs is ended instead of blocking later ones
- A file opened again right after its viewer was closed with Escape stays open with newer
  WebView2 and Edge versions, where it closed again at once
- Agent Studio no longer asks Claude or Codex to use sub-agents; starting one is the agent's own
  call or yours
- Codex chats send fewer of Agent Studio's tools with every request and keep the same Default
  reasoning on every reply

## 1.3.3 - 2026-11-13

### Fixed

- Keep syncing once a workspace passes about 500 MB: the relay saved everything it holds of a
  workspace as one text with every change, and read it back as one when it started, and a text
  has a largest size, which a workspace growing by tens of megabytes a day was days from. Past it
  no change could have been saved and a restarted relay could not have read its data. The relay
  now writes and reads its file a chat at a time, in the same format as before

## 1.3.2 - 2026-11-13

### Added

- Connections shows the overall usage of an agent's accounts on each computer, the same bars as
  under Settings → New chats, and the Agent picker keeps its width while it reads its accounts

### Fixed

- Keep the window from going blank and loading again every few seconds once your chats add up to
  several hundred megabytes, which left the app unusable: the first save after every start sent
  the whole workspace to the app as one text, and the window ran out of memory writing it. The
  window and the app now pass the workspace and the sync checkpoint a few megabytes at a time,
  and a start saves only what it changed, so a 465 MB workspace takes about 690 MB and starts
  with far shorter pauses
- Keep an answer you began in a question form when you leave its chat and come back

## 1.3.1 - 2026-11-10

### Fixed

- Keep the window from running out of memory with a large workspace: once your chats added up to
  a few hundred megabytes, the window reached the 4 GB its page can hold however much memory the
  computer had free, went blank and reloaded, several times a day. Saving and syncing now read
  the chats without the extra copies that filled it, so a 399 MB workspace takes about 640 MB
  instead of 3.1 GB, and the window starts with far shorter pauses

## 1.3.0 - 2026-11-10

### Added

- See whether your balanced accounts use more than recommended: with Start on the least used
  account on, each computer's card in Settings → New chats starts with a bar for every limit its
  accounts report, their average use against the average of their even-use guides, with the
  pace arrow
- Reorder chats, folders and computers in the sidebar: drag them, or move the focused one with
  Alt+Up and Alt+Down. On touch screens, a held row's menu has Move up and Move down. The order
  follows you to your other devices

### Changed

- List the accounts Start on the least used account chooses between by agent and then by
  computer in Settings, each checkbox leaving an account out on that computer alone, with
  Sign-in needed beside an account that must sign in there
- Show in red which part of a group of tool calls failed, such as its commands, instead of a
  Failed mark beside the group

### Fixed

- Start Claude Code installed with npm on Windows, whose recent versions run a native program,
  and show it as installed in WSL distributions
- Sync pinned chats between your devices: a pin made on one device did not reach the others and
  could be removed by a later sync
- Go on after a usage limit resets in the same CLI process: a Claude chat started a new one,
  which took in a changed CLAUDE.md again in full and could compact a long chat at once
- Keep each account's usage bars on one line in the Agent picker, lined up with the other
  accounts' bars

## 1.2.1 - 2026-11-09

### Changed

- Keep tool details and compacted context after a rewind or a fork: the next reply continues from
  a fork of the chat's session that ends at the last kept reply, instead of a new session built
  from the visible messages. When no session holds that reply, it starts from the saved messages
  and says so
- Keep a chat's session after Undo edits, and tell the next reply once that its files were
  restored

### Fixed

- Sign in to claude.ai with Continue with Google inside the app: the sign-in went to the browser
  and ended on a blank page
- Keep following a chat when its reply ends just after you send a message: the chat stopped short
  of its end

## 1.2.0 - 2026-11-04

### Added

- Turn the computer off once its chats finish: a power button beside Connections and Settings
  keeps it awake while it waits for this computer's replies, queued messages, chats going on
  after a usage limit and workflow runs, then counts down one minute with Cancel and Shut down
  now. Shutting down closes other apps without saving
- Pin chats: Pin in the chat toolbar or in a sidebar row's menu keeps a chat at the top of the
  Active or History tab it is in, on all your devices
- Bring chats back where you left them: a chat shown again after another chat or page returns to
  what you were reading, or to its end if you were following it, with what you opened in it
  still open. An artifact beside its chat keeps its tab and scroll positions, and a sub-agent's
  conversation its place

### Changed

- Publish Claude chats' pages to claude.ai right away, without waiting to be asked, and make
  later changes on top of the same artifact. Artifacts start private, and a page you ask to keep
  off claude.ai stays a file

### Fixed

- Keep Agent Studio's guidance in a Claude chat after its context is compacted: such a chat
  forgot how to show files, visuals, questions and pages, and listed its pictures' paths instead
  of showing them
- Show only the limits an account reports: a 5-hour or Weekly bar no longer reads Not reported
  on plans without that limit, in the composer, the Agent picker and Connections. Before an
  account's first reading they show Checking…
- Stop asking to turn off a plan mode that was never on: when Claude Code's safety checks refuse
  a command, such as `rm` on a variable path, the agent now hears what it hears in Claude's
  desktop app, and of plan mode only in plan mode
- Load a claude.ai artifact again beside the chat when a later reply changes it
- Give a page made from an Artifact type its card, and open it beside the chat

## 1.1.1 - 2026-10-31

### Changed

- Count a plan step from its start, so a chat's plan count in the sidebar and in its reply reads
  5/5 while the last step is in progress instead of 4/5. A finished reply still counts only the
  steps it completed

## 1.1.0 - 2026-10-30

### Added

- Open claude.ai artifacts inside the window on Windows, beside the chat or in the viewer, as the
  Claude app shows them, each Claude account in a claude.ai session of its own that you sign in
  to once
- Let screens run what they ask for at once: no approval to give, any MCP tool of the account's
  servers whether the screen declares it or not, and commands the page writes itself
- Keep a screen's context: a screen you opened stays loaded while you look at another chat,
  screen or page, and every action it runs is a job that goes on, shows its output as it arrives
  and keeps it, so a page that opens again after a reload, a restart or on your phone finds it.
  The screen's Jobs button shows each job's output, with Stop
- Reach WSL from a screen of a Windows chat, and Windows from one of a WSL chat: actions,
  commands and MCP calls can name where they run, so a screen calls the MCP servers signed in
  inside WSL, such as Linear, trying the accounts there until one has the server. Chats can list
  and try those servers before they build a page
- Give screens the clipboard, links that open in the browser, a model's answers as the screen's
  account, their saved values as they open, and chats they can send

## 1.0.3 - 2026-10-26

### Fixed

- Stop Start on the least used account from piling new chats onto one account until its 5-hour
  limit stops them all: each new chat now goes where it has the most of the 5-hour limit left,
  shared with the replies already running on each account, and the weekly limit decides only
  between accounts with about as much room, as before 1.0.0. Workflow steps and dynamic workflow
  agents without an account choose the same way

## 1.0.2 - 2026-10-23

### Added

- Play the audio files agents show you (MP3, M4A, AAC, WAV, FLAC, Ogg and WebM) in a player of
  the app's own, in the reply and larger in the file viewer, which keeps it playing as it opens
  and closes. A file that holds only sound, such as an MP4 without a picture, plays as audio

## 1.0.1 - 2026-10-23

### Fixed

- Bring the window back by itself when the engine that draws it (WebView2) fails, as it did when
  Windows ran out of memory: a window that went blank is built again at once, and one that kept
  showing the chat while saying Agent Studio stopped answering it is built again within a minute.
  Running replies carry on in the new window
- Keep the answer of a reply that finished while the window could not show it

## 1.0.0 - 2026-10-22

Agent Studio 1.0 adds workflows: static ones, graphs of steps that you and your agents draw, and
dynamic ones, where an orchestrator agent pursues a goal across chats, accounts, computers and
days. The window gets a new frame too, with the sidebar on the window itself and each page a card
beside it.

### Added

- Build static workflows from agent, message, condition, loop, wait, question, approval,
  notification, screen and workflow steps, and run them by hand, on a schedule, from a webhook, or
  when a chat's reply or another run ends, a computer comes online or a usage limit resets
- Give a dynamic workflow a goal: its orchestrator plans the work, starts agents on your computers
  and accounts, asks you when it needs to, and waits for usage limits to reset instead of stopping
- Follow each run in a live graph beside a numbered history of its steps, answer its questions
  there, and let another computer continue it when its own goes offline
- Switch between chats and workflows with the Agent and Workflow tabs in the sidebar; a new
  workflow starts as a chat with the agent that builds or runs it, Make a workflow turns a chat
  into one, and agents in any chat can list, edit and run workflows too
- Let screens call the MCP tools you allow, through the account of the chat that made them
- Open files in a viewer that covers the window, zoom images up to 1,024 times and 3D models
  towards the point under the pointer, and expand a comparison of images with a click
- Show the CSV and TSV tables, Excel workbooks, Markdown documents and MP4, MOV and WebM videos
  agents send, in the chat and in the viewer
- Zoom a 3D model or comparison in the chat with the wheel once you click it; a click elsewhere
  gives the wheel back to the chat
- Publish artifacts to claude.ai from Claude chats when you ask, with Claude Code's own Artifact
  tools, and open them from the reply
- Let a chat that a usage limit stopped continue by itself once the limit resets; its card says
  when, with Cancel
- Fade in new messages, pages and panels, give buttons a slight press, and cross-fade theme changes

### Changed

- Put the sidebar on the window, as in Linear, with the window's title and buttons beside it, and
  show chats, their side panels, Settings and Connections as cards, resized from the gap between
  them
- Make Start on the least used account prefer the account with the least of its week used while
  the accounts have room on their 5-hour limits
- Offer Run on more code blocks, now that chat agents name the shell of each command they give

### Fixed

- Keep replies running when the window reloads, which stopped every running reply and moved all
  chats to History; F5 and Ctrl+R no longer reload the window on Windows
- Stop Agent Studio from closing mid-reply when Windows runs short of memory: it now waits for
  memory, and saves large workspaces without copying them whole
- Answer the first message of a Claude chat after a restart, which failed when its CLI had left
  commands running, and stop Claude renewing a login in another chat from blocking Send and Retry
- Stop showing a notice each time a sign-in connects; the one asking you to finish signing in now
  leaves by itself
- Centre the usage limit card's words beside Switch account

## 0.11.0 - 2026-10-16

### Added

- Turn Fast mode on or off with Fast beside the message box, for the Claude and Codex models that
  offer it, or with `/fast`; when Claude says an account cannot use it, such as one without
  usage credits, the button turns orange and its hover says why
- Compare images and 3D models side by side, Free or Synced, so the panes move together; four
  files take two rows of two
- Pick the reasoning level on a slider, which the Reasoning dropdown opens
- Choose another account for a chat while its reply runs; the next message uses it
- Light 3D models flat or realistically as well as in the studio light, and pan them with the
  right button, Shift or two fingers
- Show HTML artifacts as cards instead of their code; agents preview a page before showing it,
  and pages can load pinned libraries and fonts from public CDNs
- Show each folder's icon in the Folder picker's list
- Close the image viewer and image previews with a click on the backdrop
- Keep each chat's artifact or sub-agent side panel open while other chats are shown

### Fixed

- Show the running sub-agents of a reply that took over or resumed them
- End replies that nothing runs any more, which kept their chats stuck as running
- Stop the phone Viewer from copying chats it only received, such as a chat moved to History on
  another computer
- Show textured FBX models in their painted colours

## 0.10.0 - 2026-10-14

### Added

- Snooze a chat until Agent Studio starts again: Snooze in the chat toolbar or in a chat's menu
  moves it to History, and the next time the app starts it waits at the top of the Active tab,
  where you can open it, snooze it again or close it
- Start new chats on the least used account, an option in Settings → New chats: each new chat
  starts on the account of its agent that has used the least of its 5-hour limit, or of its weekly
  limit without one, and you can leave accounts out of it
- Give each account a color of its own, which marks it in the Agent picker, in Connections and
  where a reply switched accounts; choose another in Manage account
- Show a steer as a message of your own, where the reply took it, dividing the reply there
- Show a day division where a chat continues on another day
- Show the agents' memory edits (Claude's memory, every CLAUDE.md and Codex's memories) in a
  Memories card of their own, beside Files edited
- Show each context compaction in Work history, where it happened among the reply's work
- Set up another server like the production VPS with `scripts/vps/setup.sh`

### Changed

- Stop a reply running in a long chat from freezing the window for half a second every few seconds

### Fixed

- Show what a reply writes after waiting for background work below the text it waited with
- Keep following the end of a chat when its window gets narrower on macOS, Linux and iPhone
- Keep replies running and images attaching when WebView2 restarts its network service, which made
  replies fail with "This conversation is already responding" until Agent Studio restarted

## 0.9.3 - 2026-10-11

### Added

- Discard an unsent draft from its row in the sidebar with the Move to history button chats have:
  a draft has no history to keep, so the button throws it away at once

### Fixed

- Show the Model picker properly on macOS and Linux, and in the Viewer on an iPhone, where each
  model's picture spread across its row, squeezing the names into a column of single letters,
  and the selected model's picture covered the Agent picker

## 0.9.2 - 2026-10-11

### Fixed

- Stop what a chat started when its chat goes to History or is deleted, as before 0.9.1: a chat on
  the VPS no longer leaves processes running behind it, and chats in WSL leave no files behind

## 0.9.1 - 2026-10-11

### Fixed

- Stop asking you to sign in to your Claude accounts again every morning. Checking an account
  started Claude Code renewing its expired login and ended it before the new login arrived, which
  signed the account out at its next renewal; the checks no longer renew, and Agent Studio never
  ends Claude Code in the middle of a renewal
- Stop the VPS from reading as offline. The desktop and the VPS sent their computer list back and
  forth on every sync, saving the whole workspace each time, until the VPS fell silent long enough
  for the relay to count it offline; it now stays online even while a long sync runs

## 0.9.0 - 2026-10-10

The VPS that hosts your relay is now a computer of your workspace: chats run on it while your
other devices are off, and its accounts sign in from your desktop or phone.

### Added

- Run chats on the VPS that hosts the relay. Each release installs and updates Agent Studio there by
  itself as a server, shown as VPS in Connections, the Computer picker and the sidebar: start a chat
  on it, browse its folders and use its accounts like any other computer's
- Sign in to the accounts of the VPS, or of another computer running this release, from any device.
  Open sign-in shows the page on your device, with Codex's code to enter there or a field for the
  code Claude's page shows; Add account, Connect on and Disconnect work for those computers too

### Fixed

- Remove every limit Agent Studio set on the size, number or length of your work: replies run on
  another computer no longer stop after 61 minutes, a Claude reply's edits after its hundredth are
  no longer missing from Files edited, and messages, images, files, tool results and uploads of any
  size go through; what remains is what the computer or the provider itself refuses

## 0.8.1 - 2026-10-09

### Fixed

- Stop the Viewer on a phone from closing itself while it loads a large workspace: it now keeps
  chats without the work their replies recorded, and reads a chat whole when you open it
- Stop a reload of the Viewer from marking replies still running on a computer as interrupted
- Stop chats from gaining "(conflict copy)" twins when a phone and a computer held a reply at
  different steps, or when a chat switched accounts on one of them

## 0.8.0 - 2026-10-08

Agent Studio now imports the chats Claude Code and Codex saved on this computer, signs in without a
terminal, shares settings, memories and chats with the Claude app, and runs chats on WSL folders
inside their distribution. Chats can also build lasting screens, and code blocks gain Copy and Run.

### Added

- Import the chats Claude Code and Codex saved on this computer and its WSL distributions, with
  their tool calls, files edited and images, from Settings → Workspace data → Import chats or
  /import. The first reply continues with the account that made the chat and leaves the original
  as it was
- Sign in to Claude Code and Codex from Connections with only the sign-in page in your browser,
  without a terminal
- Share settings, CLAUDE.md, memories, chats, plugins and skills with the Claude app and the
  terminal: a Claude account that uses this computer's context now works from the same files and
  keeps only its own login. On Windows, Agent Studio asks Windows once for permission to link two
  of those files
- Run chats on WSL folders inside their distribution, as the Claude app does, with its own CLIs and
  tools. Connections installs Claude Code or Codex in a distribution on request and adds this
  computer's accounts there by themselves: Codex accounts use their Windows login, and each Claude
  account signs in once inside the distribution
- Let chats build screens: lasting pages with their own interface and commands, listed in the
  sidebar's Screens tab and /screens, whose commands run only after you allow them
- Copy any code block in a reply, and run shell blocks in a console in the chat's folder
- Show a Claude question while it is being written
- Count a running chat's completed plan steps in its sidebar row
- Close a chat's phone alerts once you read it on another device
- Give each project folder its own icon, chosen once by a small model from the folder's name and
  the chat's first message
- Close an expanded Work history from its end with Collapse

### Changed

- Cut descriptions and explanatory text across the app down to labels, values, errors and warnings
- Moving a chat to History opens the next chat of the same project, or a new chat there after its
  last one

### Fixed

- Keep Claude chats past Claude Code's 30-day cleanup of old transcripts, and continue a chat whose
  transcript is gone from its saved messages instead of failing
- Stop everything a WSL chat started when you stop it, including commands and servers running on
  their own
- Say when Agent Studio stops answering its window, with Reload window, keep replies and Close from
  waiting on it, and record such freezes on this computer for diagnosis
- Stop relay connections from failing about one heartbeat in ten
- Show a running Claude reply's context from its first request, and keep it when the reply is
  stopped
- Keep a removed terminal login removed while the agent has other accounts
- Count chats waiting for your answer in the pending badge

## 0.7.0 - 2026-09-30

Sub-agents now open in a panel beside the chat, a chat's images and 3D models share one viewer, and
the Agent picker shows each account's usage and sign-in, so you can see which account to use next.

### Added

- Open a sub-agent's conversation in a panel beside the chat: its task, its messages among its own
  calls, the sub-agents it started and its result, kept whole however long. A running reply lists
  its sub-agents in its footer, with what each one is doing
- Show a chat's images and 3D models in one viewer that steps through all of them, with galleries
  for images sent together, zoom and pan, and 3D models at full detail. Other devices turn a large
  model through eight views of it
- Show each account's 5-hour and weekly usage in the Agent picker, and mark the accounts that need
  signing in; choosing one opens Connections at its Open sign-in
- Keep a reply that hit a usage limit open where it stopped, with the provider's line (such as
  "You've hit your session limit · resets 1:50pm") in a card instead of a failed answer, and Switch
  account to carry on with another account
- Send a message at once while a Claude reply only waits for background work: the message takes
  the reply over instead of waiting in the queue
- Go back to before a message with one click on Rewind here, which puts the message back in the
  composer to edit or send again
- Add a Jump to latest button, and glide down to a message you send from the end of a chat
- Show how long a running reply has run in its sidebar row, and mark a chat whose Claude monitors
  still run after its reply
- Record every call of a reply, instead of only the first 200

### Changed

- Keep a chat's CLI process until you move the chat to History, delete it or quit, instead of
  releasing it after fifteen idle minutes, so its next reply starts at once and its monitors keep
  running

### Fixed

- Keep Open sign-in available while replies run, and say why when it cannot open
- Keep a resumed sub-agent as one sub-agent, and stop showing one as failed because some of its
  own calls failed
- Open a chat at its end and keep following it, including replies that arrive from another device
- Show the model's version once in the Model dropdown, and give CLI default a mark as wide as the
  others

## 0.6.0 - 2026-09-28

Closing the window now keeps Agent Studio running in the system tray, Claude Code and Codex keep
themselves up to date, and chat images no longer travel inside every save and sync.

### Added

- Keep Agent Studio running in the system tray (the menu bar on macOS) when you close its window,
  so replies, alerts and chats started from your phone carry on. Click the tray icon to come back,
  or choose Quit Agent Studio in its menu; opening Agent Studio again shows the running window.
  Settings → Background turns this off
- Keep Claude Code and Codex up to date: the app runs their own updaters a minute after it starts
  and every six hours, with a switch for each in Settings → CLI updates and the installed version
  in Connections
- Show each model's version beside a small print of its line in the Model picker, the toolbar and
  every reply, and say under a reply's heading when it ran a different model from the one picked

### Changed

- Keep chat images once on each computer and once on the relay instead of inside the chats, so
  saving and syncing a conversation no longer carries its images

### Fixed

- Name Claude models for what the installed Claude Code runs, such as Opus 5.5, instead of
  promising "(latest)"
- Show a reply on your other devices as it is written again, not only at its plans, questions and
  end
- Stop a finished reply from flipping back to running, and an undone rewind from returning, on
  other devices
- Put the question itself in the alert for a reply's first question, instead of a generic line
- Alert for, and mark with a green dot, a reply that was still running on another computer when
  this app started, once it finishes
- Keep 3D models from going blank when a chat shows many of them, and name the reason when one
  cannot be opened, such as a compressed model
- Keep the files a reply shows in their numbered places, and open large tool results from another
  computer through the relay
- Let a Viewer tab open its saved copy after another tab removed a conversation
- Tell the model which fields to fix when it calls the image or visualization tools wrongly, so it
  retries instead of giving up

## 0.5.1 - 2026-09-27

### Fixed

- Show a sent 3D model with the textures inside it, instead of flat grey
- Deliver a reply's phone notification as soon as the reply ends, rather than one to three minutes
  later
- Stop a phone from ringing for a chat already opened on the computer that ran it

## 0.5.0 - 2026-09-26

Replies can now show you what they made — a render, a screenshot, a chart, even a 3D model — and
long conversations save and sync one chat at a time instead of the whole workspace.

### Added

- Let a reply show images from the computer it runs on, right where it explains them
- Open a glTF, GLB, OBJ, STL or FBX model the reply sends in a viewer you can turn and zoom, with
  its animations and a clip picker
- Mark a chat whose reply finished while you were elsewhere with a green dot until you open it
- Drag the conversation drawer open and closed from the left border of a phone screen
- Show each linked site's own icon before its link, in the app and in the Viewer
- Lead each edited file with the icon of its type
- Keep as many images in a conversation as you like, with up to sixteen of 16 MB in one message

### Changed

- Save and sync one conversation at a time, so typing and selecting stay smooth in a long chat
  while a reply streams
- Drop the 20 MB limit on the saved workspace
- Keep the Viewer's copy per conversation and resume its sync from the last checkpoint

## 0.4.1 - 2026-09-25

### Fixed

- Stop a short window from scrolling the title bar and sidebar off screen

## 0.4.0 - 2026-09-25

Chats no longer wait for each other, and notifications now say which chat finished and what it said.

### Added

- Run replies in several conversations at once, including chats with the same account, and stop each one on its own
- Send a chat's queued messages as soon as its reply finishes, even while another chat is open
- Title notifications with their chat and show the start of the reply, the text a stopped reply had reached, the error, or the question waiting for you
- Group History by app session, titled with the day and time Agent Studio started
- See what each running tool call is doing, such as Running `npm test`, before it folds into its group's count
- Move a chat to History from its sidebar row; moving the open chat opens the next Active one
- Keep every unsent new chat as its own draft in its folder, marked with a pen until you send or discard it

### Changed

- Remove the "An agent is responding in another conversation" notice; the sidebar shows which chats are replying
- Make Move to history the first action in the chat toolbar
- Mark chats with a running reply with a spinner and the open chat with a bar
- Show a spinner beside Responding, and a question icon and orange highlight while a reply waits for your answer
- Show sent images above the message bubble, with thumbnails that leave out file names
- Draw the Stop response icon as an outline like the other icons

### Fixed

- Show desktop notifications for a later question in a reply and for MCP input requests
- Start new chats with the agent and account you last chose, not the account of the reply that started last
- Stop "Cannot finish workspace save" errors when Agent Studio starts
- Give every chat started at the same time a generated title, not only the first two
- Return a queued message to the composer when it no longer fits the workspace, instead of dropping it
- Keep the open chat in place when a reply finishes in another chat

## 0.3.0 - 2026-09-25

Tool calls now show what ran and what came back, and each reply keeps its plan and background work in its footer row.

### Added

- See the command each tool call ran and what it returned: output with its exit code, standard error, numbered file contents, search matches, web page text and connected tool results
- See the images an agent viewed or a tool returned, and open them full size
- Give tool calls and groups icons for what they do, such as the Git logo for git commands and a flask for test runs
- Show an edit's own diff inside its tool call
- Keep complete tool outputs on the computer that ran the reply until their chat is deleted, without adding them to synced history
- Show a reply's plan, workflow runs and background work as toggles beside its elapsed time
- Count every kind of action in Work history groups, such as Read 3 files and ran 2 commands
- Show the app version and this changelog in Settings → About

### Changed

- Save and load large workspaces without blocking the window
- Look up accounts and chats faster in large workspaces

### Fixed

- Name new conversations with generated titles again
- Open Connections without freezing in large workspaces
- Keep chats responsive while the relay has nothing new
- Keep long chats responsive while selecting text
- Keep following background work after its reply ends
- Mark native workflow runs with a workflow icon in the reply row

## 0.2.1 - 2026-09-24

### Fixed

- Keep the Viewer's workspace copy in IndexedDB, so signing in works after a workspace outgrows browser local storage

## 0.2.0 - 2026-09-23

The first published release. Installed desktop apps update themselves from this version on.

### Added

- Chat with Claude, Codex and Gemini through the CLIs and subscriptions already on your computers
- Connect several accounts per agent with separate profiles, and switch accounts between replies
- Run chats on other computers and managed WSL distributions through a private relay workspace
- Follow and answer chats from the installable Viewer app on phones and in browsers
- Get desktop notifications with the Agent Studio chime, mobile push alerts, and pending chat badges
- Review each reply's reasoning, tool calls, sub-agents, hooks, and plans in Work history
- See the files each reply edited, rewind conversations, and undo recorded file edits
- Queue, steer, and stop running replies, fork conversations, and compact their context
- Answer agent questions, approve plans in Plan mode, and fill in MCP forms inside the chat
- Track 5-hour, weekly, and context usage with pace guides, credits, and estimated spend
- Manage MCP servers, plugins, skills, and hooks from Model context
- Use slash commands, skills, file and app mentions, templates, and images in the composer
- Preview HTML and SVG artifacts and interactive visualizations beside the chat
- Keep unsent drafts per chat and folder across restarts
- Choose a Dark, Light, or System appearance
- Install signed desktop updates from GitHub Releases in the background
