# The native window

Agent Studio 2.0's desktop window: GPUI draws it, in Rust, over the same core as 1.x's
(`src-tauri/core`). [docs/decisions/native-window.md](../docs/decisions/native-window.md) has why, [docs/plan.md](../docs/plan.md) what is
next. The crate is a Cargo workspace of its own, since GPUI needs a newer compiler than
`src-tauri`; `rust-toolchain.toml` names it, and `cargo` run in this folder takes it.

```bash
node scripts/native-web.mjs     # the page the web views hold, which the build embeds
cd native && cargo run          # the window, on this computer's own app data
```

A development build has the installed app's identity, so it hands over to a running app and ends.
To run beside one, give it another: `TAURI_CONFIG='{"identifier":"…","productName":"…"}' cargo run`.
Such a build neither alerts nor chimes until that is turned on in it ([notifications.md](../docs/promises/notifications.md)).

## What is where

| Place | What it holds |
|---|---|
| `src/start.rs` | The app's start, in 1.x's order: helpers, the startup guard, server mode, one instance, then the core and the window |
| `src/window/`, `shell.rs` | The window, and the shell that says where its screens go |
| `src/model/` | What the window holds of the app, for every screen to show and none to own |
| `src/sidebar/`, `now/`, `chat/`, `work/`, `composer/`, `questions/`, `panel/`, `panels/`, `screens/`, `viewers/`, `connections/`, `settings/`, `usage/`, `workflows/`, `reservations/`, `resources/`, `context/`, `history/`, `worktrees/`, `comparisons/`, `administration/` | The screens, an area each: [SCREENS.md](SCREENS.md) says what each holds and how one is made |
| `src/tray.rs`, `badge.rs` (drawn in `badge/drawn.rs`), `alerts.rs`, `autostart.rs`, `instance.rs` | What the system shows and starts of the app |
| `src/active.rs` | How long ago somebody used the computer, and what has Slack and others show them as active |
| `src/watchdog/`, `health.rs`, `updates/` | The watch over the window, and the app's updates |
| `src/look/`, `customize/` | The arrangement: how every part looks and behaves, and Customize, which changes it |
| `look/`, `markup/` | The design's stylesheets, and the engine that lays elements out and colors them by those |
| `src/kit/` | What a screen draws with: the design's elements, menus, dialogs, fields and icons |
| `src/ui/`, `motion.rs`, `wheel.rs` | What stands beneath the kit: the press, focus, scrolling, fields, spelling and kept parts |
| `src/text/` | Markdown, code in color, links, and what of any text is chosen and copied |
| `src/web/`, `web/` | Web content: the pages, their pool, the system's web views (`webview2/`, `webkit/`), and the page those hold |
| `src/client.rs` | The window as one of the interfaces of the app's API |
| `pictures/` | The proof beside the design's page (`mock/`), and the checks in real windows (`window/`) |
| `vendor/`, `gpui-fork.json` | The GPUI fork ([FORK.md](FORK.md)) |

## The look

The window is drawn as its design: [docs/standards/native-window.md](../docs/standards/native-window.md) says where that is kept, how a part
is written with `crate::kit`, and how it is proved. The design's own stylesheets (`look/*.css`) are the only
place of colors, sizes and spaces; `look/arranged.rs` holds what a reader changes of them and of what the
window does. `cx.look()` has the tokens of the same look for what is not drawn with elements: letters of
`src/text`, pictures, canvases and web pages.

Layout and text follow Chromium's rules, by which the design was made:

- `ui::init` turns on the fork's browser layout: lengths keep their fractions of a display pixel
  all through layout and are rounded only where something is painted, borders down.
- A `div()` is a block, in which the margins of neighbours collapse; in a flex column they add up.
- The window draws ClearType text as WebView2 does, and converts colors to the display's profile.
  `GPUI_DISABLE_COLOR_PROFILES=1` turns the second off.

## The controls

`src/ui` is what the kit's elements stand on. `ringed` shows the focus after a key and brings what takes
it out of sight into view. Boxes that scroll have a wheel that glides as Chromium's and its scrolling by
the middle button (`ui/scroll/pan.rs`), but over what stops that button's press, as a link does. What
`kit::sideways` scrolls has a bar that comes with the pointer, and stays while that is on it or holds
it; the others are always there. `rows` makes only those in view. One that is there to be read, as a
result or a diff, is a `stop` of the keyboard's, whose keys scroll it. The other button of the mouse
opens the menu a browser gives a field, a picture, a link and chosen text. What a user writes in a
language of theirs is checked as they write (`spelled`, `ui/spelling`), by the dictionaries of Windows.
Text that is no control's name is told to nobody: `spoken` gives it to assistive technology,
`spoken_state` has it read out as it comes, as what loads or failed is, and the tests read them with
`reads`.

## Text

`text::markdown(id, source)` is 1.x's `.prose`, with `reasoning`, `card` and `panel` for the places that
show it another way; `text::segments` hands a column an answer block by block,
so that a long one costs what is in sight. Markdown is read as marked reads it and code colored as
highlight.js colors it: both are ports, which `src/lib/native-text.test.ts` records the answers of
1.x's own for. Lines are broken and placed in Chromium's units by `src/text` itself.

`selectable(id, text)` is plain text to choose from. Whatever
draws text of its own tells it to `text::choice`, and shapes it in the runs of `text::lettered`,
which takes arrows, signs and other scripts from the fonts a browser takes them from. In tests it
notes what it draws (`Window::note_drawn_text`), or a text that is blank or out of date passes them. A
`text::region` is what one choice may go across, in the order of its `text::piece`s.

Ctrl+F finds words in the chat (`chat/find`), as a browser does whatever their case and accents. A row
out of sight is not laid out, so each piece of the chat says its texts (`Piece::says`): `text::Said` is
what an element shows, read out of its source. Long answers are told apart in the background
(`text::Passing`), where the search runs too. A row is drawn with its matches (`text::Found`) and marks
them behind its letters; one without any is drawn as ever.

## Web content

`WebPage` is one piece of it, `web_view` shows it under the name it is `named` for the keyboard, and
the pool (`src/web/pool.rs`) keeps few of them live. The system's web views, WebView2 on Windows and WebKit
on a Mac, draw beneath the window, so the chat clips a page and menus lie over it; out of sight its last picture stands for it, and under a dialog it goes on, dimmed.

- WebView2's calls wait for the browser, a page's creation for 100 ms and more, so the views have a
  thread of their own (`webview2/thread.rs`). The window's thread only asks.
- No reader waits for a browser that starts. Once the window has settled a view waits in it for the
  page that opens next (`wait_in`), awake, since waking takes time as well, and goes a minute after the
  window was hidden or minimized, with the 180 MB the browser takes. A page opens as soon as it lies still on screen, and after 120 ms on the move.
- A video or a sound gets ready beside the view (`WebPage::get_ready`): the two nearest, once the chat
  has lain still for a moment (`src/chat/ahead.rs`), as long as what the reader worked in leaves them
  room. They stand paused at their first picture, and rest until they come on screen.
- What the reader presses before a page is there goes on to it, where they pressed it (`press`): on the
  still that stands for it, and for a video on the empty room too. The keyboard goes with the press and
  never after it. Whoever went on to something else by then, with another press, the keyboard or a
  dialog, keeps that (`take_press`).
- The browser takes and gives back graphics memory as views are made, sized, hidden and shown, and
  every window's frames are late for it. So a page that opens takes the view of one out of sight, a
  view for visuals never gets smaller, and none is hidden while anything scrolls.
- What the claude.ai pages do is written to `diagnostics/claude-pages.log` (`src/web/journal.rs`,
  docs/standards/diagnostics.md).
- The page in every view (`web/`) builds 1.x's sandboxed frames with 1.x's modules from `src/lib`.
  Build it again after a change to either: `node scripts/native-web.mjs`.

On a Mac (`src/web/webkit/`):

- WebKit takes calls on the window's thread alone, and keeps that waiting for nothing: a page runs in a process
  of its own. The first view holds the thread for 100 to 200 ms, so the one that waits for the next page is made
  while nobody is at the keyboard or the pointer (`is_still`). A later one holds it for 1 to 10, since all share
  one pool of processes (`WebViews::common`).
- GPUI hides a view that no frame paints, and WebKit then stops its page. One that is to go on, as a page that
  gets ready or a video that plays, lies in a corner of the window with no opacity (`Front::show`).
- WebKit has an app answer for schemes of its own alone, so each address of the app is one there:
  `studio-file://localhost/` is `http://studio-file.localhost/` (`serves.rs`, `web/src/system.ts`). It asks for
  a WebM once and by no range, and has to be given all of it.
- Two fingers over a touchpad make one stroke, which stays with the page it began over, or with what holds that
  (`wheel.rs`, `Stroke`). The system gives each part to whatever is under the pointer by then, so those of a page's
  stroke are led back to it (`follow_strokes`), and a page that comes under another stroke leaves it. What goes on
  after the fingers left is all of one view, which stays in the window until that ends.
- WebKit follows the pointer by areas of the system's, which know nothing of what lies on top. `sieve.rs` stands
  in their place, and tells a page beneath a menu once that the pointer left.
- A key that a page has no use for does nothing in the window either (`NativeView::keep_keys`), but for the
  window's own. With Option it writes a letter where the page is written in, and is the window's anywhere else.
- Undo goes by what was written in the page that has the keyboard: each view has an undo manager of its own (the
  fork), which forgets what was written there as another page takes the view.
- What a page of claude.ai saves goes to the temporary folder first and gets its name in Downloads once it is whole
  (`saves.rs`, `viewers/saving.rs`). It goes on when that page is closed.
- A page of claude.ai has the session of its account in a store of WebKit's own, which macOS has since 14. Before
  that one opens in the browser. An older Mac has an older WebKit too: the page is built for that, and brings what
  WebKit had not yet (`web/src/older.js`), all but what a 3D model is drawn by (WebGL 2, of macOS 12). None older
  than macOS 26 was tried.

## Checks

```bash
cd native
cargo fmt --check && cargo clippy --all-targets --features pictures,checks -- -D warnings
cargo clippy --bins --features speed -- -D warnings
cargo test --lib
REAL_CHATS=<copy of the app's data> cargo test --lib every_chat_opens -- --ignored --nocapture
cd ..
# The core's own tests, built as the window has it: GPUI's crates change how JSON is written.
cargo test --manifest-path src-tauri/Cargo.toml -p agent-studio-core --features serde_json/preserve_order
REAL_CHATS=<copy of the app's data> node scripts/native-speed.mjs [part …]   # frames, thread, memory
node scripts/native-speed.mjs --pages <workspace, or an app's data> [part …] # the pages, and swaps
REAL_CHATS=<copy of the app's data> node scripts/native-start.mjs            # the app's start
node scripts/native-web-smoke.mjs [check …]       # frame whole returns colors pages made chat opens files photo pace, on a Mac too strokes covered films fields many saves
npx playwright test tests/native-escape.spec.ts   # what Escape does inside a page's frame, in Edge and in WebKit
node scripts/native-window-smoke.mjs              # the app: chats, tray, second launch, Ctrl+R
node scripts/native-composer-smoke.mjs            # writing with real keys, kept through the app's end
node scripts/native-drafts-smoke.mjs              # drafts shared with 1.x's page over the relay (npm run build first)
node scripts/native-pairing-smoke.mjs             # joins a relay by hand, and is on it again at the next start
node scripts/native-reply-smoke.mjs               # a real Claude (Haiku): a new chat, what its command prints, one 2.0.0 refused goes on, and tests come in one by one
node scripts/native-stops-smoke.mjs               # a real Claude (Haiku): chats an ended app and a (dry) restart cut off go on, and a PowerShell that stands still is told of
node scripts/native-follow-smoke.mjs              # a real Claude (Haiku) works on while somebody clicks in its chat, which follows its end
node scripts/native-started-chats-smoke.mjs       # a real Claude (Haiku) starts a chat, which wakes it as it ends
node scripts/native-messages-smoke.mjs            # a real Claude (Haiku) writes to the chat of another, which answers by itself
node scripts/native-any-chat-smoke.mjs [--codex]  # real agents (Haiku, or GPT-6 Luna) ask, tell and answer chats they did not start
node scripts/native-sub-agents-smoke.mjs          # a sub-agent of a real Claude (Haiku) hears its user, is woken through its chat and stopped
node scripts/native-heavy-smoke.mjs               # builds that the scripts of a real Claude (Haiku) start wait for a place, below the user's own programs
node scripts/native-memory-smoke.mjs              # a real Claude (Haiku) uses a skill and writes memories, which the window changes and forgets
node scripts/native-context-smoke.mjs             # a real Claude (Haiku) proposes a change of what agents are told, over the user's real files
node scripts/native-worktree-smoke.mjs            # a real Claude (Haiku) works in worktrees that take git seconds, in chats that show at once
node scripts/native-reused-worktrees-smoke.mjs    # a real Claude (Haiku) works in worktrees that chats have by turns, one of which comes back to another
node scripts/native-updates-smoke.mjs             # 1.x updates to 2.0, 2.0 to the next, still on its relay, and 1.x over it again
node scripts/native-macos-check.mjs clippy --all-targets --features pictures,checks -- -D warnings  # what only a Mac builds
npx vitest run src/lib/native-*.test.ts            # what 1.x answers, which the tests here compare
```

**Pictures.** `pictures/mock` pictures the window over the design's sample world
(`pictures/workspaces/world.json`) beside the design's own page in Edge, at the same places and in every look:
docs/standards/native-window.md#proving-it. The `pictures` example draws it, headless, and fails a shot whose marks,
drawn alone, leave other pixels than the whole window drawn again. Look at both pictures at full size: a new
control or state comes with a place there.

**Read aloud.** `src/shell_tests/keyboard.rs` goes through the whole window with Tab, and fails on a
control that says neither what it is nor what it is called, or takes the keyboard where nobody sees it.
`testing::silent` names
the texts a window draws that are told nowhere: hold an area to having none in each of its states, as
`viewers/tests/aloud.rs` and `panel/tests` do.

**Speed.** What a frame costs is held by checks that count and need no quiet computer.
`src/drawn_tests.rs` names the parts of the window each action draws anew: one more fails it. In every
test, each `settle` compares the window as it stands, kept parts and all, with the same window drawn
whole, its words too, so a part that missed what it shows fails where it is used. `src/shell_tests/swaps.rs`
notes every frame from one place to the next: the first that shows a place is what it comes to, and is
drawn at most twice. A page that scrolls is made of parts that slide (`kit::slides`), moved as they
were drawn; picture a page after dividing it, since margins no longer collapse across the edges of a part. `every_chat_opens` opens
every chat of a copy of an app's data and holds the slowest to a budget.
Milliseconds come from `scripts/native-speed.mjs` (the shell in a real window over real chats, a
part for each action, `--pages` for the pages over a fleet, `--profile` for where the thread was,
`--heap` for who holds the memory; `wheel=<how a chat's id begins>` scrolls that chat, `wheel-busy`
and `busy` have fourteen others reply meanwhile, `tests` has a reply run 400 tests, `news` tells what each
thing the window is drawn from has drawn as it changes, and `wheel-heard` scrolls while something listens as assistive
technology does; its `work` is what the window's thread did for each frame, and `display` what Windows says it
showed of them, and for how many of its own its compositor was late itself, which Windows tells from 11 on) and
`scripts/native-start.mjs` (the app from its process to its chats), and
`scripts/native-profile.mjs` reads their stacks. What they told and the rules drawn from it are in
[performance.md](../docs/standards/performance.md). Reserve the computer for them.

**Real windows.** `scripts/native-web-smoke.mjs` runs `pictures/window` with what a user does sent
as the system sends it. `whole` is the app's window over the sample world: what moves and sizes it, its own
buttons and the snap layouts, an input method, menus, a page beneath what opens, and displays at 100% and
200%. `returns` covers it, minimizes it and hides it while a reply goes on, and wants the first frame back that shows
any of what came to show all of it, with the chat at its end, as it is too once its user is back at a window that
stayed in sight beside another. `files` ends with a chat of videos (`plays.rs`): from the press to the first
new picture the window shows it allows 250 ms, on the play button, on the picture and on one just
scrolled back to, it wants a press to count that came before the video did, and nothing turning over
one that is there. `photo` tells how long a photo of 24 megapixels takes to show, and holds the
window's thread to leaving nothing waiting meanwhile. `pace` holds the window to the display: at 240 Hz
at most 1 frame of 100 late while text scrolls, a dialog blurs a 4K window or a theme changes, and 2
while visuals or videos come and go. Reserve the computer for it. `opens` has a page open as large as the
window, close and come back, and one on a claude.ai it plays itself.

**macOS.** It runs on a Mac since 2026-12-29 (a MacBook Air M1 with macOS 26.6.2). The Command Line Tools are enough to build it, since its
shaders are compiled as it starts. Where an Xcode is installed whose license nobody has accepted, set
`DEVELOPER_DIR=/Library/Developer/CommandLineTools`. What is otherwise there:

- The system draws the window's own buttons over whatever stands at its upper left, which makes room for
  them (`src/frame/mac_buttons.rs`): beside them, or beneath where that leaves too little.
- The menu bar (`src/menu_bar.rs`) shows the keys as Customize has them, and is there while no window is.
- Option writes a letter with most keys, and goes by a word with ← and →. In a field both are the field's,
  whatever else the key is for (`src/frame/keys.rs`). The owner wants no other keys there, and the Dock's number
  to count read chats as well.
- A window goes by its number, and only the window's thread may ask it how it is (`src/window/handle.rs`).
- The Dock's Quit and the end of a session go through `quit_for_the_system` (`src/window/mod.rs`), for which
  the system waits until all is saved and nothing of the app's runs.
- Web content shows in WebKit's views (Web content, above).

Tests on any computer see the window as on a Mac by `frame::AS_ON_A_MAC`. From Windows the crate and the
fork are type-checked with a clang and stand-in headers (`scripts/native-macos-check.mjs`, with
`--features checks` the checks in real windows too). On a Mac
`scripts/native-window-smoke.mjs`, `native-composer-smoke.mjs`, `native-pairing-smoke.mjs` and
`native-updates-smoke.mjs` run as here, by `scripts/mac-desktop.mjs` in place of `hidden-desktop.mjs`: a small
library in the app's own process (`mac-desktop.m`) presses, types, drags and scrolls as the system does, and reads
and pictures the window. It asks its user for no permission, but the window shows on the screen, and nobody should
use it meanwhile.
`mac-desktop.mjs` also quits an app as the Dock does (`terminate`), opens a packed one as the Finder does,
and tells how many frames the display showed. `native-package-starts.mjs` opens a finished package, by each of its two halves, as GitHub does before it
joins a beta. `scripts/native-web-smoke.mjs` runs there as well, but for `whole` and
`returns`: its windows show on the screen too, smaller than life for the scenes to fit it (`--scale`), and the samples
come from a computer with Edge (`NATIVE_SAMPLES`). `pictures/window/hands.rs` has what only a Mac does.

**GitHub's Macs.** `git push origin HEAD:refs/heads/mac-checks/<name>` has GitHub build your commit and run the core's tests and the checks above on
macOS 15, 26 and 27, with both kinds of processor (`.github/workflows/mac-checks.yml`). It takes some two hours and needs nobody's Mac. Follow it with
`gh run list --branch mac-checks/<name>` in WSL, and delete the branch when you are done: the repository is public. Each Mac leaves its pictures, and of
the web content one of the whole screen each second. What fails there for the machine's sake alone:

- "The job was not acquired by Runner of type hosted": there was none within a quarter of an hour, for macOS 27 often for hours. Ask again with
  `gh run rerun <run> --failed`.
- macOS 27 paints nothing of a page there, in Safari neither: WebKit's log says "IOSurface creation failed". The stills that stand for a page are right.
- Their screens are 1024 by 768 but for Intel's, and they draw slowly. `files` and `strokes` go by what a hand feels, and need a real Mac.

**On the owner's MacBook, from their PC.** It is a computer of Agent Studio, so a chat started there (`chat_start`) builds and looks for you.
It reads messages only between its replies: give it a whole round at a time. macOS lets it open no connection to the PC, so run a small HTTP
server on the Mac and get and put files from here, as `git bundle` and `git format-patch`. Have it look at `pmset -g batt` first, since builds
empty the battery in an hour, and tell it not to search its user's folders, for which macOS would ask them. The build and its tests take
30 GB there, the first one 15 to 25 minutes. Never end the app that is installed there, nor touch its sign-ins.

## Installers

`scripts/native-package.mjs` builds them with Tauri's bundler under 1.x's names, identity, feed and
key (`tauri.conf.json`), so each replaces the other in place and finds the other's updates. A QA
build needs an identifier, product name, `mainBinaryName` and key of its own, as
`scripts/native-updates-smoke.mjs` gives it: the installer closes every program of its own name.

A copy older than 1.5.10 that goes straight to 2.0 loses this device's settings, which only 1.5.10
moves out of WebView2's storage.
