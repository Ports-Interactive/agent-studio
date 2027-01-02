# Speed

For whoever changes something that runs often, or looks for why something is slow. The targets stand in [CLAUDE.md](../../CLAUDE.md), Speed. What the
code has to keep to is in the rules of each area. This page has why, how to find a slow part, and how to measure so that the number means something.

The app stands still when one of two threads is busy: the one that draws (the page's own, or the window's in 2.0) or, in 1.x, the native window's,
which also answers every call of the page. All that was ever slow kept one of these at work for something nobody was looking at.

## Before you change something

Ask of the new code, in this order:

1. **How often does it run?** With each word of a reply, each poll, each second, each frame or each key it is hot. Opening a chat, a page or a menu
   counts too.
2. **What does it go through?** It may go through what shows, or what changed. Never through all chats, all replies, or all that one reply has done so
   far. Real data are large: over 2,000 chats, 2 GB of work, 14,000 steps in one reply.
3. **What does it make again?** A copy, a text, a row or a frame for something that is as it was.
4. **Which thread?** What takes every reply runs on a thread of its own, and only what came of it goes back.

## What was slow, and what holds since

Each of these froze the owner's app. Look here first: the next one is probably of the same kind.

### Too much was read, copied or sent

| What happened | What it cost | What holds since |
| --- | --- | --- |
| One file held all chats, and saving one wrote them all | 914 MB for 7 MB that had changed, several times a minute; on the relay 8 to 10 seconds in which it answered nobody | A file for each chat, on the relay too, and a change names its chat ([why](../decisions/a-file-for-each-chat.md)). One that names none goes through all of them |
| Each lookup of an account read the whole workspace | 0.8 s and 900 MB each time, three or four times before a reply began | Accounts are answered from memory, one chat from its own file |
| Every poll copied, compared and saved everything | Frames dropped for 4.3 of every 12 seconds while a reply only waited | A poll asks for the relay's revision and does nothing else until that moved |
| A long chat that runs went to the relay whole with every poll | 430 ms of blocked page a poll in a chat of 9.8 MB, and 118 MB in half a minute | Copies share what did not change, and a long chat takes turns |
| It still went whole with each turn, and the relay held, checked and saved it whole | 1.2 MB a second with six chats at work, 268 MB for a new name of one, and a relay of 5 GB | The relay keeps the work and the pages of replies as pieces, which chats name ([why](../decisions/work-goes-over-once.md)) |
| Each save of a running reply wrote its whole chat to the disk, also where only the time of a command had moved on | 1,027 MB in four minutes for 0.07 MB that were new, with eight chats at work: 668 GB in 33 hours | It adds a line to a file beside the chat's, which is written whole as the reply ends ([why](../decisions/a-file-for-each-chat.md)) |
| The page read every chat through Svelte's `$state` | 3.1 GB for 399 MB of chats. A page ends at 4 GB: four crashes in a day | Whole reads go through `detached.ts` |
| All chats went between page and app as one text | A text holds 512 MB at most. The page ran out of memory 17 seconds after each start, in a loop | Lists of some 16 MB, as bytes |
| The window held the work of every reply | 851 of 878 MB, nearly all of it in History | A chat is held without its work ("light") until it is shown or at work |
| A chat read all of its pictures as it opened | 3 to 5 seconds of dropped frames for 86 pictures | A picture, a model, a table loads as it comes near the view, and the desktop's own by its address, never through the script. In 1.x every byte still goes through the native window's thread, which copies it for WebView2, so it helps only together with loading few at once |
| 2.0 went through all chats at its start to see which had workflows | 57 s, for which the list of workflows waited | It reads the light ones too: 3.7 s |

### Work grew with what was there already

| What happened | What it cost | What holds since |
| --- | --- | --- |
| Each event of a reply searched all of its blocks | 4.5 ms an event at 14,708 blocks, and 66 s to follow that reply again, which is longer than a silent window is left alone | An index of the reply's blocks. Nothing that runs with an event may grow with the reply |
| Every message of an open sub-agent was drawn again with each update | 45 ms an update at 300 messages | What was rendered once is kept by its text |
| How much of a limit each chat used was worked out from every reply, every five seconds | 64 ms at 4,092 replies: the window froze 9.1 times a minute, where the release before did 2.4 times | A thread of its own, which is told only what changed |
| 2.0 asked a table for each of 2,619 chats, several times for each thing that happened | 7 ms | One list with the answers beside it (`Workspace::all`): 1.5 ms |

### More was drawn than had changed

| What happened | What it cost | What holds since |
| --- | --- | --- |
| Closed parts of a chat stayed in the page | Seconds, as a text selection crossed them: Chromium styles all of what is hidden that way at once | What is closed is not there until it is opened, and then `display: none` while closed |
| An `svg` turned | One spinner kept the page busy for 559 ms of each second at 239 Hz, where a still window takes 16 to 23 | An HTML box turns, with the icon in it. Two motions take two boxes: what two animations move at once, or one still holds after its end (`animation-fill-mode: both`), goes through the page's thread as well |
| 2.0 drew a page whole for each notch of the wheel | 3.6 ms a frame on a quiet computer, 6.3 ms on a busy one, where 58% of the frames came late | Parts that slide, moved as they were drawn: 0.9 and 1.2 ms |
| What a call returned drew every row in sight, as it arrived | 20 to 30 ms | It is counted for its call and draws that row alone (`work/opened.rs`) |
| A sub-agent's row was told of with each message it wrote | The whole window, each time | A row is told of only where it has news, which words are not (`Row::is_no_news_to`), and what stands beside a chat that writes reads its own part of that alone (`chat::shown_of`, `work::within::Inside`) |
| What went on in other chats was drawn at once, in the middle of a scroll | Gaps of 14 to 20 ms, 2 to 9% of the frames late | It waits its turn: a quarter of a frame's time for all of it, and each for a quarter of a second at most, or for 24 frames where a full computer takes longer for those |
| A rule such as `.columns > div:hover` could be of any box | The whole window followed the pointer | The engine asks which rules can be of an element where it stands |
| A workflow of 116 steps drew what lay outside the canvas | 20 ms a frame as it was moved | Only what shows: 4.4 ms |
| The square for each test of a run was an element, 400 of them at most | 8 to 20 ms with each that came in, and 6 in every frame as all turned green | They are one element (`El::boxes`): 2 ms in the middle, 5 in the slowest hundredth |

### A frame came late, or nobody saw it

The app's own checks said 1 to 6% late while the owner saw it stutter on a full computer and Chrome not.

| What happened | What it cost | What holds since |
| --- | --- | --- |
| 2.0's window heard of each frame by a message, and of what was dispatched to it. Messages go through the system's window manager, whose one lock all programs share, and one of low priority may hold that and wait for a processor itself | Every tenth frame began more than 4 ms late and some 50, also with the processors half busy. 11 of a hundred frames of the display showed the picture before again. Chrome's pages are drawn by processes that never go there | The window's thread is told by an event, and draws what moves before it looks for messages (`calls.rs` and `goes_round` in the GPUI fork). A frame of what moves calls nothing of the window manager's. Of the 11 (0 to 28 in twelve runs) 0.3 are left while a chat scrolls and 1.2 beside 14 that reply, 2.1 at most, where 1 is the target |
| Each frame began as the compositor said that it was done with the last one (`DwmFlush`), which is 2 ms into the 4 a display at 240 Hz shows it for, and later the busier the computer is | 16 to 31 of a hundred came too late to be shown next, and the checks did not see it: they counted from one such signal to the next | It begins with the display's own, as in Chromium (`vsync.rs` in the fork), and the checks ask Windows what was shown |
| One that came late gave its place to the next | Each long frame was a stutter, of a picture that stood twice as long and one that nobody saw | While something glides each is shown in its turn (`Window::moves_on`): one is in hand from the first late one on, and the next that takes up to 8 ms leaves no gap |

Of the window manager's calls these wait for its lock: `PostMessage`, `GetMessage` and the other waits for a message, `RedrawWindow`,
`ValidateRect`, `GetCursorPos`, `SetCursor`, `WindowFromPoint`, `GetWindowPlacement`, `EnumWindows`. These do not: `GetClientRect`, `IsZoomed`,
`IsIconic`, `ScreenToClient`, `MonitorFromWindow`, `GetKeyState`, and `PeekMessage` where there is no message.

## What costs a frame in 2.0

The rules for kept parts, parts that slide and news are in the rules of the native window, `native-app.md` and `native-drawing.md`. What they come to:

- `window.refresh()`, a notified shell and a move of the keyboard's focus draw the whole window: 3 to 4 ms, and 9 to 20 ms with what opens then.
- What a view draws is made ten times faster than it is laid out and painted. So something that many events may change is made again, compared by all
  it shows, and mostly not drawn.
- A value on an element (`El::own`, `El::style`) makes another element of all that is in it. What changes with every frame goes through `El::adjust`.
- What stands beside a page is kept as well. Drawn with each frame of it the sidebar took a tenth of that on every page, so the shell has it drawn
  again only as something of it changes (`Sidebar::in_box`).
- A frame is drawn again until nothing changes any more, four times at most, before it shows. So say how wide something will be
  (`ui::container_width_of`, `El::comes_out`), or each opening costs two drawings.
- A page of parts that slide is laid out whole for each size of the window. Resizing is therefore the slowest thing there is.
- What only turns or pulses costs the window's thread nothing. With only marks moving the graphics card is at 1.8%, where drawing the window for them
  took 9.6%.

## Measuring

**The computer.** Reserve it (`pc_reserve`). Beside other chats' builds the same build read 0.6% late once and 4.6% the next time.

**Compare two builds, never one with a number from last week.** Take turns between them, or run both at the same moment, each in a browser of its own,
so that they share whatever else goes on. Do it twice.

**Measure what is felt.** A quiet computer hides it: a page that took 93% of a core had 0.7% of its frames late there, and 58% on the computer as the
owner uses it, full of other chats' builds. So judge by the room that is left, which is the time the thread worked, and take late frames as the second
number. One long chat at rest shows nothing: take chats at work with long replies. A result that looks too good may not have scrolled at all.

**Ask the display.** When a frame was drawn says nothing of when it was seen. `display` in what `native-speed.mjs` prints is Windows' own account: of a
hundred frames of the display how many had nothing new while the window moved, and how many of the window's nobody saw, each at least. It tells apart
those the compositor was late for itself, at which every window stands still: a plain window beside ours did at the same ones. Take it on a full
computer, in turns with the build before.

**2.0.** `REAL_CHATS=<copy of the app's data> node scripts/native-speed.mjs [part …]` does each action in the real window over those chats,
`node scripts/native-speed.mjs --pages <workspace, or an app's data> [part …]` the pages and the ways between places (`accounts` and `swaps` below),
`--profile` says where the thread was, `--heap` who holds the memory, and `REAL_CHATS=<copy> node scripts/native-start.mjs` times the start.
[native/README.md](../../native/README.md) has the commands. What it took on 23 December 2026, on the reserved computer over 2,188 chats, before the
design was drawn:

| Part | Late | Longest gap | The thread worked | 1.x: late, gap |
| --- | --- | --- | --- | --- |
| `wheel`, a chat scrolls | 0 to 0.1% | 7 ms | 38% | 1.5%, 11 ms |
| `text`, a reply streams words | 0 to 0.2% | 7 ms | 18% | 16.4%, 20 ms |
| `calls`, a reply streams calls | 0% | 6 ms | 34% | 22.6%, 37 ms |
| `type` | 0.3% | 8 ms | 8% | 3.7%, 67 ms |
| `point-sidebar` | 0.2 to 0.3% | 9 ms | 15% | 7.1%, 11 ms |
| `open`, one chat after another | 1.7 to 2.6% | 19 ms | 15% | 2.7%, 79 ms |
| `open-largest`, 268 MB | 1.2 to 1.7% | 12 ms | 23% | |
| `dialog`, with its blur | 1.2 to 1.8% | 11 ms | 15% | |
| `drag-window`, resized | 2 to 3.2% | 10 ms | 42% | |
| `accounts`, the wheel over Connections | 0% | 5 ms | 26% | 0.2%, 9 ms |
| `swaps`, from page to page | 1.5 to 1.7% | 34 ms | 28% | 2%, 128 ms, beside other work |

**Drawn as its design,** over 2,400 chats beside the build of the day before (25 December 2026): `wheel` 0.3 to 0.4% late at 35% of the thread,
`wheel-largest` 0.4 to 0.8% at 48%, `text` 0.5% at 28%, `calls` 0.8% at 31%, `type` 0.5% at 9%, `open` 3.2% (1.6 to 2 before) at 27%, brought to 17%
since, `menu` 2.3% (0.1 before), `dialog` 1.5%. The whole window took 4.1 ms to draw where it had taken 2.6. Take these for the design's, and not for
the cost of your change.

**The rows of the list and Customize,** in turns with the window before them (30 December 2026). The wheel over the list draws one line a frame where
it drew 39. Of a hundred frames the slowest took 7 to 9 ms before and 3.4 since, the middle one 2.1 and 1.5; beside thirty chats at work, 16 to 28 and
8, 3 to 6 and 3 to 4. At rest the lights that pass take the window's thread from 4.6 to 5.4%. The window of Customize's sample is drawn whole in some
10 ms as something of it is another, and moved in 1.1 to 1.7 a frame.

The first frame came 0.16 to 0.3 s after the process began and the chats 0.28 s after that at most. The app rested at 245 MB, and at 335 after 200
chats, where 1.x took 1.6 GB.

**The page** (1.x and the phone):

- Headless Edge (`channel: 'msedge'`) has the engine of the installed WebView2. Pair the page with a real relay, as `tests/performance.spec.ts` does:
  without one the cost of the polls is out of sight.
- A `longtask` observer tells the freezes, `Performance.getMetrics` over CDP the time of scripts and styles, its profiler who took it. For styles, a
  trace with `disabled-by-default-blink.debug` has the time of each selector. Compare the thread's time and not the gaps between frames, which drift
  from run to run.
- Memory: `HeapProfiler.collectGarbage`, then `Runtime.getHeapUsage`. A sampling heap profile that begins before the page loads names who holds it,
  through source maps (`build.sourcemap`).
- Something that moves: pause the page's animations one at a time (`document.getAnimations()`) and compare the thread's time for each second.
- With the owner's real chats, talk to the browser over CDP alone. Playwright keeps the body of every request, which froze the page for 100 to 260 ms
  with each save and looked like the app's own fault. Hand the chats over from a small HTTP server, since they fit into no binding. Give the relay the
  state and the revisions of the same `sync-state.json`, so that the page goes on as after a start and not with a first sync. Print times and counts,
  never what a chat says.
- For a second version, `git archive` it into a folder of its own, link `node_modules`, give its `vite.config.js` another `cacheDir`, and name the
  folder of the linked `node_modules` in `server.fs.allow`, or Vite refuses what lies there. Two servers over one `node_modules/.vite` prepare their
  libraries against each other.

**The native window of 1.x** from outside: send it `WM_NULL` with `SendMessageTimeout` every 20 ms. While the page is stuck it still answers within
milliseconds; while its own thread is, it doesn't. A renderer near 4 GB of private memory is about to end. The times at which `workspace.json` and
`sync-state.json` change tell of saves that never stop.

## What fails when it gets slow

What can be counted is checked by counting, since that needs no quiet computer:

- `src/lib/performance-guards.test.ts`: a copy of the whole workspace, a synchronous command, a closed part that stays in the page. An exception goes
  into its list with its reason.
- `tests/performance.spec.ts`, over a workspace as heavy as a real one with a real relay: what a poll, a save and an upload carry is counted at every
  run. The times are held on a computer of your own only, since hosted ones share their processors. Give a budget less room once the code is faster,
  but enough for a full run in parallel.
- Every browser test of the desktop fails on a chat's part that was changed in place, and on an `svg` that turns without end.
- `native/src/drawn_tests.rs` names the parts of the window each action draws; one more fails. `native/src/shell_tests/swaps.rs` holds the first frame
  of a place to what it comes to. `every_chat_opens` draws every chat of a copy of real ones, with five times the room they take.
- `node scripts/native-web-smoke.mjs pace` holds a real window to the display.
