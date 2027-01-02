# What is next

What was decided and is not built, what waits for the owner, which faults are known, and which choices nobody has confirmed. A line goes as it is
done. Why something is the way it is stands in the decisions, what must stay true in the promises ([the map](README.md)).

**Due on 1 January 2027:** Gemini 3.8 Flash and 3.6 Flash cost twice as much from then ($1.50, $0.15 and $7.50 a million tokens), and both price
tables have December's (`GEMINI_RATES` in `src/lib/limit-replies.ts`, `GEMINI` in `native/src/usage/estimate/rates.rs`). A reply's price has to go by
its day, or every older reply is priced anew. Google's page says the same on that day, and that from 12 January 2027 writing the cache costs 1.25 times
the input for every Gemini 4 model, which neither table knows. The owner was told of it with 2.0.6 and has not said yes to it yet.

## 2.0 becomes the stable release

2.0 goes out on the Beta channel since 24 December 2026, for Windows, and since 2.0.6 for Macs too, while 1.x is the stable release. A push of `2.0` to
`main` publishes nothing until `systems` in `scripts/release.ts` names Linux as well. Before that:

- **The packages for Linux** come back into the workflow of the releases. The window has never run there, where it has no icon in the tray yet
  (`native/src/tray.rs`), so closing it quits. A stable release then has to wait for all packages, the Mac's too, which a beta does not
  ([releases.md](standards/releases.md)).
- **An AppImage of 2.0 has to update itself.** `native/src/updates/bundle.rs` takes it for a package of a distribution, so one that came from 1.x
  would stay where it is for good.
- **The relay's key has to be kept on Linux,** as it is on Windows and on a Mac (`src-tauri/core/src/relay/credentials.rs`). There the app forgets its
  relay each time it closes, and no phone reaches that computer until the key is entered again.
- **Web content on Linux.** GPUI has no views for it there: until it has, web content opens in windows of its own, or Linux stays on 1.x.
- **The owner has worked in it for a while,** and every check passes on the commit that goes out. 1.x stays there to download, and can read the chats.
- **A person offers GPUI's makers what the fork changed,** if anybody does: they want to talk with one before any code (`native/FORK.md`).

## In the design of 2.0, and not built

- **Of a workflow's settings:** the exit codes that count as done, a worktree for each step, limits of money and of time, "Reached when" and "Asks
  you" of a goal, "On the phone too", and a Wait step that waits for a usage limit. The core has none of them yet.
- **How far** a working chat or a running check is: nothing tells it to the window.
- **Files dropped on a web page,** as an artifact or a screen, do not reach it, and nothing can be dragged within one. A screen reader finds nothing
  inside one.

## Waits for the owner's pick

- **The first press on a video or a sound that was watched to its end** does nothing now and then, in 2.0.5 and 2.0.6 alike. Found as 2.0.6 was checked,
  and mended with a test on the branch `agent-studio/press-on-a-film-that-was-over` of the repository on their computer.
- **Move to history in 2.0** goes on to the first chat of any folder once the folder has none left (`next_after` in `native/src/sidebar/actions.rs`),
  and a test holds it. For 1.x they had asked to stay in the folder: a new chat there, "never another folder's chat".
- **Folders in 1.x still go by the latest chat.** 2.0 and the phone keep them in place since 26 December 2026. Bring it to `development`
  (`src/lib/sidebar-order.ts`, `src/lib/locations.ts`), or leave 1.x as it is until 2.0 is stable.
- **Limits nobody asked for.**
  - A workflow's Merge step: text over 128 MiB fails the step, and JSON deeper than 64 levels becomes text
    (`src-tauri/core/src/workflows/engine/steps.rs`).
  - A merge train is stopped after three hours, and takes 32 branches at most (`LONGEST` and `config` in `src-tauri/core/src/reservations/train.rs`).
  - In the page code longer than 65,536 characters has no colors (`src/lib/markdown.ts`), and the links of a session's 501st site have no mark
    (`src/lib/link-marks.ts`). 2.0 has neither.
  - Zoom in 2.0's Customize goes from 80 to 125% and the sizes of letters to 17, 20 and 16 pixels, where the keys zoom from 50 to 300% and 1.x's
    letters go to 20, 28 and 24 (`native/src/customize/choices.rs`).
- **What a screen runs** is waited for by an update, but not by Quit, and Shut down when chats finish neither waits for it nor names it, so a build
  that a screen started is cut off (`release_for_shutdown` in `src-tauri/core/src/lib.rs`).

## Not built, and nobody has decided

- **Comparing:** in project folders of other computers; the same next message to every run; a command for each folder before the runs start, as
  `npm ci`; the runs' files side by side; a list of all comparisons with who was picked, and tasks kept to run again as a model comes out. On the
  phone every column but the first shows its run without the work it recorded.
- **Worktrees:** fetching before a start; submodules, which Git leaves empty in a new one, and with which one is neither reused nor cleaned up by itself
  once a chat brought them there; a command before a chat starts. 1.x and the phone have
  neither a new branch to start on nor a way to move a chat that has begun into one.
- **Which command of a chat works,** as a measurement waits for it. A reading tells of a whole chat. So where one runs two long jobs at once, others may
  wait with long work for half an hour in vain. And a long job may be let in that the measurement then waits for: beside a poll of half an hour whose
  chat started `vitest --watch` before the measurement asked, or beside a script that waits while a second one works and pauses for a moment. The app
  knows since 31 December for which command a program runs (`ceiling::names::given`), so each could be read by itself, but not inside WSL nor for what
  Claude Code runs in PowerShell.
- **Show me as active in Slack and Discord** does nothing while a program that runs as administrator is in front, and Settings doesn't tell when that
  was. On a Mac nothing offers it: its user would have to allow the app to control the computer first.
- **1.x and the phone:** a run that failed goes on from its failed step in 2.0 alone.
- Nothing tells an agent that its own account nears its limit. It learns so only from `chat_accounts`.

## Known faults

Found on the way and mended by nobody. Most were seen in December 2026, many by reading alone: look whether one is still there before you begin.

### What can cost somebody their work

- **Deleting a comparison takes all work of its runs without a word.** Every run's worktree goes by force and its branch with it, commits included
  (`remove_trees` in `src-tauri/core/src/worktrees.rs`). The question before names neither the other runs nor the worktrees (`along` in
  `native/src/sidebar/deletion.rs`, and the dialog in `+page.svelte`), and where 2.0 is told not to ask, it asks nothing.
- **Deleting a chat deletes the chats its agent started first.** If its own reply cannot be stopped then, it stays, and they are gone (`delete` in
  `native/src/sidebar/deletion.rs`, `deleteChats` in `+page.svelte`). Stop all of them first, then delete.
- **An agent that saves a workflow without naming the version it read** writes over what its user changed meanwhile: `revision` is optional in
  `workflow_save`.
- **1.x on a Mac** ends at once with the system's own Quit: it waits for no save and no reply (`src-tauri/src/lib.rs`).
- A phone that signs out, or whose access is taken while it is open, loses what was changed on it and had not gone out yet (`endBrowserSession` in
  `transport.ts`).
- **A restart of the computer can miss that the end of a chat was not saved.** `release_owned_work` (`src-tauri/core/src/lib.rs`) gives what ended half
  a second to be recorded, and only then does `loses` (`restart.rs`) ask what is in no file yet. On a busy computer one comes later, and with a full
  disk its end is lost without a word. `what_the_disk_does_not_take_as_the_computer_restarts_is_not_lost_with_it` fails by that in two of eight runs
  beside its neighbours. Wait until no record runs any more, and not for a time.
- One missing file under `sync-chats/` makes the whole baseline count for nothing, and chats deleted elsewhere come back.
- Nobody misses a file of `chat-additions/` that something else took, such as a virus scanner. While a reply runs its next save puts all of it back.
  After a crash the reply that was cut off reads as it began, and what a sub-agent told after its reply ended reads as it stood then. The steps come
  back from the relay. Without one they are gone, and in 1.x the answer so far is in any case.
- A server whose disk refuses a write can lose a reply that ended, or send a queued message twice.
- What is typed in 2.0 in the first moment, before the chats are read, is lost as they come.

### Accounts and other computers

- **2.0's Stop of a WSL distribution starts it again:** right after `wsl --terminate` the window looks for the CLIs of every distribution, which runs
  a shell in it (`Matrix::set_running`, `clis.refreshed`), and so does each return to the window while no reply runs. Leave out what Windows says is
  stopped.
- **"Sign out" in 2.0 signs nobody out.** It lets go of the account, and its login stays on that computer's disk (`letting_go.rs`; 1.x says
  "Disconnect"). Once the Undo is gone nothing leads back to that folder, and nothing ever deletes it. The claude.ai login of the account's pages
  stays as well (`claude-ai/<account>`).
- The only account of an agent on a computer cannot be let go of where it is the terminal's login: the next look at the CLIs adds it again.
- What a CLI in WSL renews can be cut off: `Executable::renewal_lock` knows no lock there (`providers.rs`), so a login can end.
- A Codex login of Windows that another account took the place of is still lent to WSL.
- **Stop from another device reaches only replies asked for through the relay.** One that its computer sent itself, as every message that waited,
  can't be ended from the phone (`relay/server.ts`, `v1/jobs/<id>/cancel`). Its computer names it in every heartbeat, so the relay could hand that
  one the Stop.
- **While the relay is away 2.0 says of every other computer that it is offline** ("VPS is offline.", `native/src/composer/standing.rs`), also for the
  minute in which the relay is updated, while the replies there run on. It is the relay that does not answer.
- **A relay that gets another address is refused by every computer that knew it** (`bind_workspace` in `relay.rs`), so the server can't move to
  another name.
- Anybody can keep everybody from signing in to a relay behind a proxy: ten attempts a minute are counted by the address of the connection, which is
  the proxy's for all (`relay/web.ts`). Read the client's address from the proxy, and only from it.
- A comparison deleted on another device leaves its worktrees on the computer that made them, for good: a whole checkout for each run (`deleted` in
  `native/src/comparisons/mod.rs`, `removeWorktreesOf` in `+page.svelte`).
- "Check for updates" of the CLIs leaves out a WSL distribution that does not run, and says nothing of it (`installations` in `cli_updates.rs`).

### Chats and replies

- A chat renamed on one computer can get its old name back where its reply went on on another (`same_run` in `relay_sync/chats.rs`, and `sameRun`).
- **A sub-agent on Haiku leaves aside what its user writes to it.** It comes with the result of a call (`background_work/tells.rs`), and Haiku 5.5
  takes it for words of that result: none of six believed it on 31 December 2026, where four of four on Sonnet 5.6 and on Opus 5.6 did. The owner had
  2.0.5 go out so. `scripts/native-sub-agents-smoke.mjs` asks Haiku, and fails by it in most runs.
- **A Codex chat whose session is gone can't go on at all.** Claude's and Gemini's begin anew from the saved messages (`codex_chat.rs`).
- A chat whose last account was removed can't go on on another one: `source_profile` in `providers/sessions.rs` finds no profile. A fork of it can.
- **A changed text under Instructions for every Claude chat** starts the CLI of every open Claude chat anew with its next message
  (`pool::fingerprint`), which ends what that had left running. And for nothing: Claude Code keeps the prompt a session began with, so a chat begun
  before never hears the change.
- **One file that can't be taken back takes Undo edits from its whole reply** (private, a link, outside the folder, no text): `checkpoint` in
  `undo.rs` gives up at the first.
- In 2.0 a drag on Reasoning chooses each level it comes over, Persistent too, so one that goes too far sets the chat to work for hours
  (`native/src/composer/engine/stairs.rs`).
- What a chat had left running after its reply ended, such as a server its user tries or a Monitor, ends with a restart or a quit, and nothing says so
  afterwards. Restart to update ends it as well, and is open while it runs (`install_gate`).
- What an agent has yet to hear of a chat it started or, in 2.0, asked something is kept in memory alone (`unheard` in `started_chats.rs`,
  `questions` and `unread` in `reservations.rs`): where that chat ended while the app was closed, nothing wakes it.
- A start of the app on one computer moves a chat to History in which another computer is just replying (`stays` in `native/src/sidebar/opening.rs`).
- A message that begins with a path of one part, as `/tmp is full`, is taken for an unknown command and stays in the box (`token` in
  `native/src/composer/commands.rs`, `commandToken` in `src/lib/commands.ts`). A skill can't be steered into a Codex reply by the Steer button, though
  the core takes it (`is_held`, `steerHeld`).
- 1.x and the phone: one file that is no image keeps all that were dropped with it from being attached (`readAttachments` in `+page.svelte`).
- In a Codex goal, what an earlier turn said stands below the next turn's steps. A first wait can show its note twice.
- A draft that was emptied on another device is kept (`takeEntry` in `draft-exchange.ts`), and a chat turned into a workflow stays read-only until a
  reload (1.x and the phone).
- With Node's `dot` reporter a group counts as a test in 2.0 (`native/src/work/tested/runners.rs`): it writes the same sign for both, and no sum.
- A build or a test run that waits at the gate says in 2.0 "Starts once earlier calls end.", though no call holds it (`Holds::of` in
  `native/src/chat/story/inside.rs`).
- In 1.x and on the phone nobody sees any more what they answered to a question, but where Claude used its own tool to ask: the form goes once it is
  sent. A link to a mail address does nothing there.
- 2.0 says "No file has changed." also of a chat whose agent changed files by commands (`draw` and `tile` in `native/src/panel/changes.rs`), where
  only the edit tools' changes are known.
- 2.0 begins a visual anew once it was out of sight while more than four other pages were live (`KEPT` in `native/src/web/pool.rs`): a slider somebody
  set is back at its start.
- **A screen or a visual that a chat of 2.0 made may not work in 1.x:** `development` has no `src/lib/kit`, so the page's script ends at its first
  call of `kit`. 1.x could carry the kit without telling its agents of it.
- A link to another site does nothing in a page of the app, and neither the reader nor the agent is told. On the phone a shown file can't be saved at
  all, in 1.x only a picture.

### Limits, costs and workflows

- In 2.0 the disc of a chat at its limit runs down over the last five hours only, so one that waits for a weekly limit stays whole for days
  (`FIVE_HOURS` in `native/src/sidebar/lights.rs`). 1.x's shows the share of the whole wait.
- In 2.0 the sum of a chat's cost does not say that some of its replies told none (`chat_total` in `native/src/usage/mod.rs`), a reply from before 22
  September 2026 shows what its chat had cost as its own (`native/src/usage/reply.rs`), and time that nobody recorded counts as "The rest"
  (`native/src/panel/time.rs`).
- 2.0's Compact meters show the whole computer alone (`native/src/resources/mod.rs`), where the owner had asked for the app's part apart. A screen
  reader hears only "This computer" of them. On a Mac Usage → Computer says "Reads this computer…" for good.
- **A step that uses a screen of a computer that is off fails its run,** where every other step waits: the relay answers `host_offline`
  (`relay/server.ts`).
- **A workflow's command fails its step where the app that runs it quits or is updated** ("Its command was stopped."), as the server's is with each
  release, while after a crash it runs again. `Jobs::shutdown` in `screens/jobs.rs` leaves it as the user's own Stop does.
- A chat whose worktree did not fit keeps the disk it began on. The refusal names Settings → Worktrees, but another folder there helps new chats
  alone.
- Where the clocks change before a weekly limit resets, what is expected of it steps up an hour early or late until then: its days are counted as 24
  hours each (`pace.ts`, `pace.rs`, `workflows/usage.rs`).
- Usage's table in 2.0 has columns for 5 hours, a week and 30 days: a limit of any other length shows there only once its account is opened, and one of
  28 days stands under 30 (`Kind` in `native/src/usage/page/limits.rs`). No provider has one today.
- In 2.0 the accounts under More room on this computer, and those of Usage by Least used first, change places as readings come while one looks at them
  (`native/src/usage/panel/limits.rs` and `page/limits.rs`).

### Measurements and builds

- **A message sent to a chat that measures in the background ends its reservation:** the reply it takes over ends, and only turns go on with the next
  one (`run_ended` in `reservations.rs`). The measurement runs on, the others begin beside it, and its agent is not told.
- **Gemini chats have no gate and no `pc_*` tools** (`runner.rs`), so their builds run into other chats' measurements. And `chat_message` says "Sent"
  for one that replies, though it can read none: asked to hand over, it keeps a measurement closed until its reply ends.
- 1.x alone: a message to a reply that only waits costs the landing turn after five minutes, and its agents are still offered the graphics card alone
  for frame times.

### Windows, looks and the rest

- 2.0's Find covers the chat alone, where 1.x's browser also found in Settings, Connections, Costs, workflows, screens, files and sub-agents.
- In a window of 2.0 as narrow as a phone, which its zoom can make, the chat list gives each row 31 pixels and draws it 44 high, so the one that shows
  lies over the next (`.as[data-phone] .row` in `app.css`; `Sizes` in `native/src/sidebar/lines.rs` knows no such window).
- **In 2.0 one new chat is open at a time** (`Place::NewChat` has no id). So the Chat tab of a workflow that has no chat yet closes the tab of a message
  that waits unsent, even one that is kept open, though the message stays among the new chats. Left with nothing written in it and followed by another
  new chat, that Chat tab takes its workflow off the way back. Each new chat in a tab of its own would mend both.
- A window whose own thread stands still for good gets a report and no way out: the tray's menu, Ctrl+R and Quit are all answered by that very thread.
  The watch has a thread of its own and could offer to end the app in good order. On a Mac a window that stopped drawing is never built again.
- **Taking out or turning off a plugin says less than it does.** On an account that shares this computer's Claude or Codex it goes for all of them and
  for the terminal (`plugins.rs`, `mcp.rs`). 2.0 asks "It goes from this profile.", 1.x "from this CLI profile?".
- Somebody who had the font "System" in 1.x may get another one in 2.0 (`taken_over` keeps the word as if it were a family). A theme of one's own that
  is deleted in 2.0 gives way to Leaf, in 1.x to the one it began as. A color that would not be readable shows as another in 2.0 without
  a word.
- In a theme of one's own whose text is a middle grey, whose page is white and whose list is almost black, the quieter words of the list cannot be read
  (`secondary` and `muted` in both `themeLook`s are worked out for the page and the list at once).
- In a theme of one's own whose cards have a color much like that of work or of done, a word in that color on a card cannot be read. Both are worked out
  for the page and what lies a little above it (`readsOn` in `src/lib/row-ways.ts`, `reads_on` in `native/src/look/ways.rs`), and not for the color
  that theme names for its cards.
- In Leaf Light the green of commands and the orange of waiting are nearly one color to whoever cannot see red: 2.5 apart in OKLab, where 8 is the
  least and Paper has 9.2. In the bar of a reply's time and in Usage → Time only their order, a gap and their names tell them apart. `#1aa56c` for the
  `commands` of `leaf-light` stands apart by 9.4.
- `ScreenView.svelte` has a function that is never called where an `$effect` was meant, so the sidebar never hears of a screen's running jobs (1.x and
  the phone).

### In 1.x alone, mended in 2.0

- What an agent's CLI begins by itself while the app still saves the reply before it goes unseen (`Runs::adopt` in `runner.rs`; 7d6bdab65).
- An Undo of edits that breaks off half way leaves some files as before and others not, until it is pressed again (`apply` in `undo.rs`; f74191d64).

### Inside

- **Every change of a chat but what its running reply adds writes it whole to this computer's disk:** 268 MB for a new name of the owner's largest,
  and each chat twice or so for a reply. It could name its pieces there as on the relay ([why it does not](decisions/work-goes-over-once.md)): first a
  1.x that reads such files, then the version that writes them.
- **The sync, the lists of workflows and the alerts read a chat whole after each save of its running reply:** 18 MB a second with eight chats of up to
  23 MB at work, from the system's memory. They could ask for what was added since.
- **Every answer to an upload, and every look at what moved, lists the revisions of all chats:** 138 KB for 2,984 of them, more than most uploads have
  now, and for the phone every few seconds while something is at work. What moved since the revision its asker has would do (`manifest` in
  `relay/server.ts`).
- **A release build under another identity turns the owner's computer off** with Shut down when chats finish: `shutdown.rs` goes by
  `cfg!(debug_assertions)`, while the restart beside it goes by what only the released app says of itself (`Restarts` in `native/src/start.rs`). Have
  both go by that.
- **The signing key can't be changed.** The app and the VPS are made for a release signed with the old key that brings the new public one, and the
  workflow refuses it: `release.ts assets` checks each package against the key in its own files.
- The desktop asks for the icon of any site a reply links to, also at an address of the own network, without a press (`site_icons.rs`). The relay
  refuses such addresses.
- While Claude plans, a command that writes runs without a question: only its own tools for editing are refused.
- A tool of another server that an agent reaches through Agent Studio's own `call_mcp_tool` is no work that a measurement waits for: that call has no
  id, and its server runs outside the chat's programs (`screens/tools.rs`).
- A command that gets no processor on a full computer counts as idle (`machine::IDLE_CORE`), so a measurement may open beside it. An app that was made
  to stand still during one stays so while its chat is asked to hand over (`Reservation::frozen`).
- Opening a chat (1.7 to 2.6% of its frames) and resizing (2 to 3.2%, a third over Connections) are later than 1 in 100. Each start works for some
  five seconds of a processor, and nobody looked at what.
- On a full computer a frame that brings news of any chat takes 7 to 8 ms: the message box and the tabs mark themselves as changed with each piece of
  it (`follow` in `composer/view.rs`, `TopTabs::new`), and so wait for no turn. Only where something glides is there a frame in hand for it.
- `native-web-smoke.mjs pace` fails at the three of its nine movements that draw the whole window with each frame, also while little else runs: 5 to
  9 ms for one, where the display has 4.2 (1 January 2027, and no different in the build before).
- Now and then the system's compositor is late itself, and a plain window beside ours stood still at the same frames of the display: 0 to 25 of a hundred
  in twelve runs, while a game of another chat took 15% of the graphics card. The owner's display can take a window without the compositor
  (`CheckHardwareCompositionSupport`), which would spare it those. Nobody tried it: the window would have to be opaque and alone in its swap chain,
  and it shows only on a desktop that somebody looks at.
- The window's thread stood still for 10 seconds and more three times in two days (2.0.4; 29 December 2026 08:40, 30 December 09:05 and 20:31, the
  last for 62). In that dump it works in the app's own code, which a release has no names for, and nobody looked what at. The dumps of the others show
  it idle: one is written after the 10 seconds, which on a full computer takes some more, and by then the thread goes on (`frozen` in `watchdog.rs`).
- An account that shares with another one whose `autoMemoryDirectory` begins with `~/` gets no context from it, but an error (`shared_context.rs`).
- What a release that failed on the VPS had written stays there for good, as large as all chats each time. No backup of the relay's data leaves the
  VPS.
- An updater of the VPS that ends in the twenty seconds in which it watches the host it went back to starts that host again, whatever replies there by
  then (`activateHost` in `scripts/vps/update.ts`, step `back`). It could watch the one that runs, as it does with a new one.
- `look::crosses_since` always answers None, so `motion::crossing` never runs: both can go, or a theme fades over again as in 1.x. 2.0's waves of the
  last ten minutes draw a line across the time in which the window was hidden (`wave` in `native/src/resources/page.rs`).
- Both import dialogs can still say that they list the 5,000 most recent chats of each place. The core has no such cut any more, so the words and
  `truncated` can go.
- The window's crate still has the server's branches the server no longer runs (`SERVER_SILENCE` in `watchdog.rs`, `tray.rs`, `updates.rs`).
- The page stands on Svelte 5.57, behind a workaround for a fault that 5.63 no longer has (`.claude/rules/artifacts.md`). Some 110 files were never
  formatted with Prettier, and nothing checks it.
- `scripts/desktop-notification-controls.mjs` looks for the notifications where they no longer are. `scripts/context-wsl-native-smoke.mjs` tries the
  way WSL was reached before each distribution became a computer: `scripts/wsl-computers-native-smoke.mjs` took its place, so it can go.
- The script that prints why WebView2 crashed, `artifacts/desktop-oom/crashpad-keys.mjs`, is only in the owner's checkout. It belongs into `scripts/`.
- The front page, `README.md`, was only mended where it was wrong. Much of it describes 1.x and the code.

### Tests that fail now and then, their cause not found

- `tests/notifications.spec.ts`, an alert that is taken back on the phone: about one in six beside other work, in Edge, and half of them on a full
  computer. `showNotification` answers that it shows, and `getNotifications` right after has none, also of a message that the test hands the worker
  itself: Edge or Windows loses it, more time changes nothing, and nothing of ours takes part.
- `tests/model-viewer.spec.ts`, a double click that flies there, in WebKit with four workers: one in four.
- `tests/compare-files.spec.ts` reads two panes across a jump: the file viewer draws its content for two frames before its heading is measured.
- `tests/screens.spec.ts`: a click that misses once in 300, in WebKit.
- `src/lib/activity.test.ts`, the copies of a reply with thousands of calls: 500 ms, which it passes by a little on a full computer (526). It holds
  that the blocks are not searched for each call, so it could count the looks at them and not the time.
- `tests/appearance.spec.ts`, the window that opens in its theme before the app has loaded: in WebKit it fails each time over the built page, whose
  scripts come from the browser's cache past the test that holds them back. Over the development server it passes.
- `a_turn_a_parked_process_starts_by_itself_is_answered_as_a_reply_would` (`runner_claude_tests.rs`): once in nine runs its pretend CLI, in
  PowerShell, said nothing for 20 seconds beside 1,300 tests and other builds. Alone it takes 0.7.
- `scripts/native-web-smoke.mjs files`: 250 ms from a press to a video's picture, while another program holds the graphics card. On a full computer a
  page takes seconds to come at all, or its video plays and the pictures come too seldom to tell, and the check says so ("its page was not there",
  "its pictures came too seldom"): run it with nothing else at work.
- `scripts/native-web-smoke.mjs pages` on Windows: none of the letters typed into a page's field came, twice in some 130 runs, both on a full
  computer. The field had the keyboard. A page kept busy for half a second, and the call that gives the page the keyboard held back for up to 300 ms,
  lost none. The check says since then what the page heard.
- `scripts/native-window-smoke.mjs` stops at a menu that assistive technology is not told of, on a full computer.
- **A start of 2.0 whose window does not come for 20 seconds and more:** three times on a full computer, in the checks of real windows, where it takes
  0.6 to 3 otherwise (1 January 2027). The dump has the window's thread in `GetICMProfileW` (`color_profile.rs` of the GPUI fork), for which Windows
  waited to load the library that reads color profiles. Asked for beside that thread, the window would come without it.
- Unit tests that start programs, and those that read the whole source, as `performance-guards.test.ts` (1 s alone, 5 to 8 s beside builds), run past
  their five seconds on a full computer: `--testTimeout=60000` tells that from a fault.

## Left as they are, with a review that named them

Rare, mostly older than the change whose review found them, and here so that the next review need not find them again.

- **Macs and the releases:** a keychain that takes another relay key and then does not give it back has that one at the next start, though the app says
  that nothing was changed. Whoever goes back to 1.5.11 on a Mac, and pairs with a relay and leaves it there, finds the one of 2.0 again afterwards.
  On GitHub a third job that waits for the turn to publish takes the place of the second, which is then started again by hand. No check sees what a
  library outside macOS's frameworks lacks on an older macOS.
- **Sync and the relay:** 64 chats that wait for an image nobody here has, or one above 48 MB, hold back what else would be sent; settings changed
  during a first sync wait for its end; a chat deleted here as a sync reads it ends that sync with an error, and the next one goes on. An app that is
  ended by force, or a phone's page that is closed, in the moment between saving what came and noting that it came, some milliseconds, takes it for
  its own change: a message taken back elsewhere then comes back and goes, and what changes once more is kept twice. So it is where one is ended in an
  upload that a full disk could not note, and where the answer to an upload is lost and the relay is from before 1 January 2027, which can't say that
  it took it. Going back to a version from before pieces, which compares everything anew, can undo a name that another device gave a chat in the
  moments before. A message that waited can go twice where the computer that sends it runs a version from before then. It goes with the account or model
  from before where its writer's device, the relay or that computer runs one from before 31 December 2026. Of two choices for one chat, made on two
  devices that did not know of each other's, the clocks say which is the later, so one that is far behind loses. A message written there in the same
  moment can go with the one before, where the reply it waits for ends between two uploads of one sync.
- **Replies:** one that another turn follows within a second has no last reading of its account; a message that takes a waiting reply over and is
  refused at the limit in that moment leaves its chat without a plan to go on; a chat moved to another account whose first reply there was stopped
  before it began takes a message for the old account's session; a CLI that stops reading while it is written to hears no Stop; an edit that a
  sub-agent is making at the very moment a message takes its reply over stands with neither reply, so no Undo knows it; what Undo edits took comes
  back only while its toast stands; a Gemini chat goes on from its saved messages after a rewind and on a fork.
- **After a restart:** a reply that begins in the last moment before it is cut off as any other; a chat that saved for it can still be woken by its
  own Monitor, and is told and waited for again.
- **Worktrees:** two devices that act on one within the same moment.
- **Worktrees by turns, and the clean-up** (eleven looks, the last on 31 December 2026): a server of tools that its own settings have run in an old
  worktree still works there; what an agent types into a shell that runs already is not looked at; a disk that is mounted in a folder outside
  `/mnt`, `/media` and `/Volumes` is not told from a folder somebody emptied; an old file that somebody moves into a folder `….removing-…` between two
  starts goes with that; a file written within one tick of the clock, with its old time put back, is not noticed; the window of an app before this
  one says yes to what lies there as it asks; a number that a stream cuts in two stays as it is; a finished chat somebody opened by hand in
  another's folder does not keep that from a removal its user asks for.
- **Artifacts and panels in 2.0:** a reply of another computer does not say which publish asked to be opened, nor their order; the panel over a narrow
  page and the one beside a wide one are closed each for itself; where all chats share one panel, a file opened beside one chat keeps another's
  artifact away; on Windows Escape does not close a page of claude.ai that fills the window once the keyboard is in it, since WebView2 does not say
  what a page had no use for.
- **The sidebar of 2.0:** within the 180 ms in which rows slide a press may miss its row; a line whose chat goes during a drag is blank.
- **Customize in 2.0:** in a window 280 pixels wide, which three times the size makes of the smallest, its head has no room for the name of the part. In
  one as low as that, 213 pixels, an update that is ready or a restart on its way takes the room of the list of Settings.
- **The chat of 2.0:** text shown as it grows can be chosen from the line before for a frame or two; under 200 pixels of width a time leaves its
  step's heading; whoever goes to another chat before their message shows is followed there slowly; a grouped label with a part in red can wrap with
  room to spare.
- **Marks and names:** a phone's row of a comparison goes by its first run alone; a session in a terminal with the very name of a chat is taken for
  that chat; the badge is blurred on a second display of another scale until the next count.
- **Usage:** an attempt at a reset credit whose outcome is unclear is known only while the app is open; only Codex says that another login took an
  account's place.
- **Chats that write to each other in 2.0:** where the chat that asked and the one it asked run on two computers, an answer can come in two parts,
  what that one wrote before a third one had answered it, and then the rest. Where the user moves the chat that asked to another computer in the
  seconds in which the answer comes, both computers may tell it. What an account has left is asked before a chat goes on with what an agent wrote or
  answered, by that agent's computer and not by the one that runs the chat. What was read of it within 20 seconds counts, and what was read before
  where the new reading fails or takes more than 15. So a chat can begin on an account that another one used up since: it stops at its limit then, of
  which whoever asked hears. One that is at its limit is asked again every five minutes while an answer waits for it.
- **Reservations:** what a script starts inside WSL is not seen, and to Windows all of WSL has the priority of a program of the user's; a measurement
  can begin beside a build that gets no processor on a full computer; a Codex build whose question ran out of time holds no memory; what a sub-agent
  sends to the background after a message took over its reply is followed by nobody; a note between chats that nobody read is lost without a word
  where its sender's reply has ended too; an agent whose own call hangs hears that its work may have stalled only once that call ends; the history
  keeps every merge train and every wait for a slot, and no window shows them. What a Mac and Linux lack stands in [the promises](promises/reservations.md#on-a-mac-and-on-linux).
- **The limit for heavy work of 2.0:** where Windows does not say how much memory is free, heavy work starts all the same, and where it says nothing
  as the app starts, none is kept free until Settings changes it or the next start; a script goes by the name its command gives it (`node run.mjs`), so
  those of two projects by one name go by what the last run of either did, until something tells the folder of a program as it begins; what a check
  takes beside a build of its own chat counts as that build's growth, so another may start on memory the first has yet to take; a program that a
  measurement holds in the moment another reason held it too stays still if the app crashes right then; a reply that waits in `pc_wait` beside a call
  the gate holds counts as on hold only until the first of the two ends; where Windows cannot tell of a chat's programs,
  what its commands say of themselves is all that counts; `pc_status` tells every agent the commands of the others as they were written, builds that
  wait among them, and a password may stand in one.
- **Workflows:** after a conflict the page's engine can leave an agent running which the app's does not, and a template writes an object's keys sorted
  in the app and as they came in the page. Two whose triggers each take what the other one does set each other off without end.
- **On a Mac:** Stop ends a CLI that ignores it, but not a command that runs in a group of its own; what the pointer lit in a page stays lit beneath a
  menu that a key opened, until the pointer moves; Escape that closes a dialog of claude.ai's own closes with it the page that fills the window, since
  WebKit hands that key back as one nobody used; a development build ends on macOS 11 as it opens its first page; Settings says that this computer
  syncs with none while macOS asks for the password of a locked keychain; two quick presses on the × of the last tab close it and zoom the window,
  since the second counts as a double click on the free row there, where the first has to have begun as well (`ui/title_bar.rs`). With a mouse the
  scroll bars stay in sight: that of a dark page which does not say that it is dark is white, and on macOS 15 a second thumb lies beside the first, as
  in Safari.
- The core's own tests do not build on Linux (`wsl.rs`). Emphasis in Geist shows upright in 1.x and on the phone, which load the font without its
  italics.
- A chat's context (`context_history`): a record whose earlier lines were changed by hand is not read again until the app starts; two scripts of Codex
  that run at once are both called after the later one.
- What agents are told (`context_files`): a file replaced by one as large and of the very same time counts as the same; between the last look at a
  file and its writing another program may still write it; the chats of all proposals share one folder, so one's script could change another's copies;
  instructions further down that git does not track are not found.
- A sub-agent's page: a message about one that is rewound in the chat, or taken from its queue on the phone, comes back into the chat's box as plain
  text; words count as passed on with the first message its agent wrote to that sub-agent afterwards, for no record says what that held; what a
  sub-agent changed after its reply handed over its process counts in the next reply alone; a phone's page that is open since before the relay's
  update can take from a queued message whom it is about; what a sub-agent had read and its agent had yet to hear as the app ended, that one never
  hears.

## Never tried

What only tests, stand-ins or a hidden desktop have shown. Whoever has the thing at hand looks at it there once.

- **A Mac:** 2.0 ran there first on 29 December 2026, on one MacBook with macOS 26, and since then on GitHub's, with macOS 15, 26 and 27 and with both
  kinds of processor. Never tried: macOS 11 to 14, what a page paints on macOS 27 (GitHub's paints none, in no app), alerts, a real reply from the
  check's own login, a real touchpad, Split View, sleep, chats of Claude and Codex that measure and build side by side, a sign-in on claude.ai and a
  file saved from there.
- **2.0 on Linux;** on Windows a touchpad, a touch screen, a real screen reader, a second taskbar.
- **Worktrees by turns** on a disk without folder links, as one with exFAT or a share of another computer, and on a Mac. The core's own tests of them
  ran on Linux itself on 31 December 2026.
- **A real iPhone** with most of what reaches the phone since December: WebKit on Windows stood for it. A phone's sign-in on a real server with a
  second person's workspace.
- **A real restart** of the computer by the app, and what Windows says to an app then. The permission prompt of Windows on a real first start.
- The MSI of 2.0 over an installed 1.x MSI. A pull request changed on GitHub from the window. Going back from a beta to a stable release on the VPS,
  and the withdrawal of a release.
- **Another real computer over the real relay** for: what a chat's context holds, all that agents are told, skills and memories, live output of a
  command, a started chat there.
- **What pytest, Go, nextest and Deno print as their tests run.** 2.0 counts them by what others show of that (`native/src/work/tested/runners.rs`),
  where it has seen the real output of Cargo, Vitest, Jest, Mocha, Playwright and Node.
- **Codex and Gemini** in the restart's dialog, as agents of a workflow, and in a reply another device asks for. An orchestrator on a real model with
  the app as its engine. A webhook and a Watch trigger's command on a real computer.
- **Rewind, fork, compaction, answers as JSON and a steer with a real CLI in WSL,** on a Mac, on Linux, with a separate profile and asked for by a
  phone. Fast mode really served fast, a busy Claude model that gave way to the next, an imported Claude chat that goes on by the dialog.
- A real usage limit reached and reset, and a real compaction of an idle chat, in 2.0. A real quota that ends in a Gemini chat. Codex's own estimate
  of a thread's credits, which was empty for every account so far.
- **What a user writes to a sub-agent** that works in WSL or on another real computer, and between two releases of which one knows nothing of it.
- **Codex's apps by `$`** with a real catalog: Codex's service answered 403 to the app in September 2026, while the same CLI listed them from a
  terminal.
- **Pages:** comments on a claude.ai page, a page's own data store and publishing from WSL, each with a real login; what Codex is told of its page on
  a Mac, on Linux and on a server; a claude.ai page whose browser process ends while it shows.
- **Run** in a terminal of macOS and Linux, in PowerShell 7, and on a Windows without Git. A real server that asks for a page to be opened, answered
  with yes. A paid evaluation of a plugin. An MCP sign-in whose browser is on another device.

## Chosen by an agent, never confirmed

They hold until the owner says otherwise. Ask before you take one for their wish.

- **The limit for heavy work:** a chat's own tests and checks mark no row and have no card while others wait for their place, as builds, games and turns
  do; the numbers in Settings are lists to choose from rather than fields; on another computer than the owner's it begins with one place for each four
  threads, two at least, and an eighth of the memory.
- **Memories of a reply:** a folder's list counts for none; one both read and written counts as written; Edit changes a file whole.
- **A chat's context:** the two pictures and the two lists are switched by icons and begin with 1B and 2A; Compact now looks at the last reply and
  always asks; replies that only compacted have no number; closing the panel leaves an opened page. In the web of memories a project's name brings it
  close, and a dot that is let go of goes back.
- **What agents are told:** one count of chats stands for every kind of file; switches go into the user's own settings; a change can be taken back for
  a month; the agents of proposals have no tools of other servers, and their chats share a folder Context in the sidebar.
- **A sub-agent's page:** pictures reach it as files; where its chat runs, what is about it goes into that reply at once; the menu has what ended last
  first; one whose model nobody told is the robot alone; × on a message that waits in the chat takes one back to the sub-agent's box; what one opens
  of its chat's context stands over its page; the phone shows what was written to one as plain lines.
- **A chat that a workflow's run started:** the panel beside it shows all and changes nothing, but its pull request can still be merged and closed.
- **After a restart:** a hang of PowerShell is known after some 45 seconds, and only there Restart… is offered; what was asked stays answerable; the
  phone has Continue and nothing of the restart.
- **Worktrees:** Stop leaves one that is being made to the next message; a second chat on its branch joins it.
- **Worktrees by turns, and the clean-up:** the two limits stand under the projects, so that a switch pressed stays under the pointer; one that is
  kept has a pin, and no chat gets it but one begun there; a chat that comes back takes the one it had, while that is free; a project is listed once
  one of its chats had a worktree; a worktree goes a day after its chat was used last; in a repository without a remote what is committed counts as
  safe; what a build made is told by a tool's own folder, by its tag or by the file beside it, whoever wrote in there, and all else that Git ignores
  is the chat's; where something is at each free one just as a chat begins, it looks again for about a second before it gets a new one; a deletion
  asks once more where the worktree holds more than it told; a link that leads out of a worktree goes as its chat lets go of that, so the next one
  may have to install a package; one that Git was told to lock stays; on a disk without folder links the switch says why it stays off.
- **The list of 2.0:** three seconds for a pointer that rests; what ends closes up at once; room at the end of a scrolled list stays while the pointer
  is on a row. Folders go by first use, with Standalone last and a new one at the end. Snoozed chats of History hold those that are back as well, and
  pinned ones.
- **Messages that wait** go to the account the chat was moved to, wait while its account cannot answer, and can be taken back on any device. The
  button that sends queues rather than stops as soon as something is written, and no key stops a reply. Two drafts written at once are put together
  rather than one chosen.
- **Going back:** each place is once on the way of a tab, by when it showed last, so whoever goes from one chat to another and back again has the
  first but once; what is open in another tab is left out, and a tab that stays leads nowhere; where no tabs are seen, as in a window as narrow as a
  phone, it goes by all of the window, and there it has the key and the mouse alone; pages of Usage and of Settings are no steps of their own; each
  message that is not sent yet is one, and is left out while another tab shows a new chat, of which one is open at a time; a memory that was open
  already as one came to its chat stays open as one goes back from there; the button of a page in the sidebar leads to the chat one came from, and
  not to the page before; a chat that goes to History on another device stays on the way.
- **Scrolling:** what changes elsewhere may show a quarter of a second later while something moves; a screen reader hears of it every two seconds.
- **Find:** F3 with the bar closed opens it on the last words, and Escape closes it only while the keyboard is in it.
- **Commands that only read:** a question to Git counts as a read; a read its agent described keeps a row of its own; what a read printed shows only
  once its row is opened. Pictures an agent looked at show without a press in 2.0, eight at most. What a running command prints has its error lines in
  red until it went well.
- **An answer from its top:** the chat stays at the answer while a queued message's reply works below it; one this window has not shown since it
  started opens at its end.
- **New chats on the account with the most room:** 30 points of the 5-hour limit count as room on a week's last day, and accounts within 5 points of
  each other take turns.
- **After a limit:** a minute past the reset, and twice as long each time it comes to nothing, to 32 minutes.
- **What is expected of a limit:** whole numbers decide of one shared out by days, so 29% used where 29% is expected is on pace, though it were 29.4%.
- **Agents that write to other chats of 2.0:** one that needs something itself leaves alone a chat that was cut off, failed, stopped at its limit, was
  just rewound or has a plan of Codex's to carry out. A chat that ended its reply without answering a question goes on with it. An answer waits for a
  chat that was put away until it is back, and for one that was stopped until its next reply. One whose question its user took back is told nothing.
  What its account has left is asked before such a message, and before a chat goes on with an answer, unless that was within 20 seconds: that takes 15
  seconds at most. In Plan mode an agent has no chat go on, also none it started. A chat that answered an agent is compacted at rest as before, and a
  list of chats has 40 lines unless more are asked for.
- **Time and costs:** what comes first where several things hold a reply up at once: its user, a compaction, the model, hooks, calls and sub-agents,
  background work. Hours against normal are read with 100 points of normal use beside each.
- **How long chats take (2.0, Usage → Time):** [what an average counts](decisions/how-long-chats-take-over-time.md); a press on a week has all that
  stands below tell of that week, against the one before; the differences turn to models and projects, and a press on one shows it alone; the line of
  Today tells of the 24 hours up to each hour; the page opens on the average chat and its lines after each start.
- **Waits on the computer:** a measurement holds the others after three minutes, short work is what ends within five, only games and editors wait once
  what it waits for has run for half an hour, and longer in each round for what was let in meanwhile, which lets a measurement begin later (four
  minutes on average, two and a half hours at worst), a build is held without a word for two minutes (20 seconds in Codex), and a forgotten server is
  told of after 20 seconds.
- **Workflows:** an orchestrator at its limit goes on with another account of its agent, also where the user chose its account, and may read and write
  to every chat. In 2.0 deleting a run takes its chats along unless one turns that off. A workflow's chat in a narrow panel has its row of tools go on
  in a second line.
- **Screens and artifacts:** a connected tool that the screen's own account lacks is called as any other account of that place that has it. Closed and
  opened again, an artifact begins at its top in 1.x and where it was left in 2.0.
- **Looks (1.x, December):** each device keeps a look of its own; the 22 themes and the six fonts beside Geist; visuals go by the chat's letters and
  screens by the window's, while artifact pages keep their own. In 2.0 the badge's amber of a failure ends as it was seen, and a workflow that asks
  counts too.
- **Accounts:** the switch for renewing a name everywhere is on unless both logins are known to differ; a separate name keeps the color of the old
  account; a reply that nothing runs is ended after two looks 20 seconds apart.
- **The server:** it is published as a lone program outside `latest.json`, and a first one that does not stay up is stopped.
- **Previews built for the owner** alert nobody either, until that is turned on in them.
- **On a Mac:** Apple's `security` keeps the relay's key in the keychain, so any program of the user can ask for it there, as on Windows; the app and
  its agents look for programs where the user's own terminal said at the start before; a chime counts as played while the lid is closed, where macOS
  plays none.
- **Betas for a Mac** come out without waiting for one: the Mac's package joins them later.
- **The installer on Windows** waits half a minute for the app's file to be free, and then asks whether to close a copy that still runs. It ends every
  program called `agent-studio.exe` once the file is free, a build of another chat's too.
- **Web content on a Mac:** two fingers that pinch zoom a 3D model, as on Windows; a page's menu is WebKit's without what means nothing here, such as
  Reload; what a claude.ai page saves goes to Downloads, and a line says so; before macOS 14 that page opens in the browser.
- **Escape in a page that fills the window** closes it, on every system, unless something came of the key in the page itself.
