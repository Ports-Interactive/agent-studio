# The native window

Agent Studio 2.0's desktop window: GPUI draws it, in Rust, over the same core as 1.x's
(`src-tauri/core`). [docs/MIGRATION-2.0.md](../docs/MIGRATION-2.0.md) is the plan and says where it
stands. The crate is a Cargo workspace of its own, since GPUI needs a newer compiler than
`src-tauri`; `rust-toolchain.toml` names it, and `cargo` run in this folder takes it.

```bash
node scripts/native-web.mjs     # the page the web views hold, which the build embeds
cd native && cargo run          # the window, on this computer's own app data
```

A development build has the installed app's identity, so it hands over to a running app and ends.
To run beside one, give it another: `TAURI_CONFIG='{"identifier":"…","productName":"…"}' cargo run`.

## What is where

| Place | What it holds |
|---|---|
| `src/start.rs` | The app's start, in 1.x's order: helpers, the startup guard, server mode, one instance, then the core and the window |
| `src/window/`, `shell.rs` | The window, and the shell that says where its screens go |
| `src/model/` | What the window holds of the app, for every screen to show and none to own |
| `src/sidebar/`, `now/`, `chat/`, `work/`, `composer/`, `questions/`, `panels/`, `screens/`, `viewers/`, `connections/`, `settings/`, `usage/`, `workflows/`, `reservations/`, `resources/`, `context/`, `history/`, `worktrees/`, `comparisons/`, `administration/` | The screens, an area each: [SCREENS.md](SCREENS.md) says what each replaces and how one is made |
| `src/tray.rs`, `badge.rs`, `alerts.rs`, `autostart.rs`, `instance.rs` | What the system shows and starts of the app |
| `src/watchdog/`, `health.rs`, `updates/` | The watch over the window, and the app's updates |
| `src/look/` | The tokens, themes, fonts and sizes of Settings → Appearance |
| `src/ui/`, `motion.rs`, `wheel.rs` | The controls, how they move, and the wheel |
| `src/text/` | Markdown, code in color, links, and what of any text is chosen and copied |
| `src/web/`, `web/` | Web content: the pages, their pool, WebView2, and the page the views hold |
| `src/client.rs` | The window as one of the interfaces of the app's API |
| `pictures/` | The picture checks and the checks in real windows |
| `vendor/`, `gpui-fork.json` | The GPUI fork ([FORK.md](FORK.md)) |

## The look

`look/sheet.rs` reads the tokens from 1.x's own `src/lib/theme.css`, and `look/themes.rs` works the
themes out as `src/lib/themes.ts` does; `src/lib/native-look.test.ts` records what 1.x answers, and
the tests here compare it. Elements draw with `cx.look()` and never with a color or a size of their
own, so another theme, font, size or corner reaches all of them.

Layout, text and colors follow Chromium's rules, which 1.x's look depends on:

- `ui::init` turns on the fork's browser layout: lengths keep their fractions of a display pixel
  all through layout and are rounded only where something is painted, borders down.
- A `div()` is a block, in which the margins of neighbours collapse; in a flex column they add up.
- `sized()` gives text the line height its font asks for in whole pixels, `leading()` a multiple.
- The window draws ClearType text as WebView2 does, and converts colors to the display's profile.
  `GPUI_DISABLE_COLOR_PROFILES=1` turns the second off.

## The controls

Each control of `src/ui` names the 1.x component or class it is, and stands on GPUI Kit's unstyled
one for the keyboard, the focus and what assistive technology reads. `Held` keeps what the pointer
and the keyboard do to it, `ringed` shows the focus after a key and brings what takes it out of sight
into view, `scaled` gives while it is pressed, `faded` fades it as one picture, and `hint` says the
name of an icon alone. Boxes that scroll are `scroll_box`, `scroll_list` or `text_area`: Edge's
scrollbar, a wheel that glides as Chromium's, and Chromium's scrolling by the middle button
(`ui/scroll/pan.rs`), but over what stops that button's press, as a link does. A `long_column` in one
makes only the rows in view.
One that is there to be read, as a result or a diff, is a `stop` of the keyboard's, whose keys scroll it.
The other button of the mouse opens the menu a browser gives a field, a picture, a link and chosen text.
What a user writes in a language of theirs is checked as they write (`spelled`, `ui/spelling`), by the
dictionaries of Windows.

`flow` is text of more than one size on its lines, with commands and names to press in it.
`live_mark` draws an icon whose parts move as a CSS animation's keyframes have them, by the window
alone. `report` is the large window that tells a lot, over the app. Text that is no control's name is
told to nobody: `spoken` gives it to assistive technology, `spoken_state` has it read out as it comes,
as what loads or failed is, and the tests read them with `reads`.

## Text

`text::markdown(id, source)` is 1.x's `.prose`, with `comment`, `reasoning`, `artifacts` and `inert`
for the places that show it another way; `text::segments` hands a column an answer block by block,
so that a long one costs what is in sight. Markdown is read as marked reads it and code colored as
highlight.js colors it: both are ports, which `src/lib/native-text.test.ts` records the answers of
1.x's own for. Lines are broken and placed in Chromium's units by `src/text` itself.

`selectable(id, text)` is plain text to choose from, and `text::source` code by itself. Whatever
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
the pool (`src/web/pool.rs`) keeps few of them live. WebView2 draws beneath the window, so the chat
clips a page and menus lie over it; under a dialog and out of sight its last picture stands for it.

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
  docs/DIAGNOSTICS.md).
- The page in every view (`web/`) builds 1.x's sandboxed frames with 1.x's modules from `src/lib`.
  Build it again after a change to either: `node scripts/native-web.mjs`.

## Checks

```bash
cd native
cargo fmt --check && cargo clippy --all-targets --features pictures,checks -- -D warnings
cargo test --lib
node pictures/compare.mjs [scene …] [--all]       # every control beside 1.x's
REAL_CHATS=<copy of the app's data> cargo test --lib every_chat_opens -- --ignored --nocapture
cd ..
# The core's own tests, built as the window has it: GPUI's crates change how JSON is written.
cargo test --manifest-path src-tauri/Cargo.toml -p agent-studio-core --features serde_json/preserve_order
REAL_CHATS=<copy of the app's data> node scripts/native-speed.mjs [part …]   # frames, thread, memory
node scripts/native-speed.mjs --pages <workspace, or an app's data> [part …] # the pages, and swaps
REAL_CHATS=<copy of the app's data> node scripts/native-start.mjs            # the app's start
node scripts/native-web-smoke.mjs [check …]       # frame colors pages chat files photo pace
node scripts/native-window-smoke.mjs              # the app: chats, tray, second launch, Ctrl+R
node scripts/native-composer-smoke.mjs            # writing with real keys, kept through the app's end
node scripts/native-drafts-smoke.mjs              # drafts shared with 1.x's page over the relay (npm run build first)
node scripts/native-reply-smoke.mjs               # a real Claude (Haiku): a new chat, and one 2.0.0 refused goes on
node scripts/native-started-chats-smoke.mjs       # a real Claude (Haiku) starts a chat, which wakes it as it ends
node scripts/native-updates-smoke.mjs             # 1.x updates to 2.0, 2.0 to the next, and 1.x over it again
node scripts/native-macos-check.mjs clippy -- -D warnings   # what only a Mac builds
npx vitest run src/lib/native-*.test.ts            # what 1.x answers, which the tests here compare
```

**Pictures.** `pictures/scenes.json` lists the scenes, their shots and the steps before each. The
page side (`pictures/page/scenes/*.svelte`) mounts 1.x's own components and classes in Edge; the
native side (`pictures/native/scenes/*.rs`) lays the same out with the controls, headless, or in a
real window on a desktop nobody sees where a scene has web pages (`"inWindow": true`). A scene of
the whole window opens 1.x's page as its users have it, built once for its sources.
`compare.mjs` fails on a part that lies elsewhere, on one that looks too different, and on a color
only one side has, and writes `artifacts/native-pictures/index.html` with both sides and their
difference. With `"whole": true` it compares all of the picture too, by squares of 16 pixels, and
says where one differs: that is how something missing shows that no part names. There it also tells
what is too small for a square's mean, such as an arrow or a dash only one side has, and where letters
have colored edges, as ClearType's, on one side and gray ones on the other. Both draw ClearType, at 150%
unless a scene has a `"scale"` of its own. A new control comes with a scene, and a
screen of part 2 with its own. What is meant to look otherwise than in 1.x a scene tells in
`"differs"`, each with its `"why"` and the area it is `"at"`, the `"names"` of it or those of what has
other `"tones"`, or that its `"letters"` have other edges or its smallest `"bits"` lie elsewhere, and
the check then tells it apart from what is out of place. A page that seems out of place is pictured once more, since a busy browser draws one a
pixel off now and then. `--built` draws with the native side as it was built last, so that its sources
can be edited meanwhile.

A step does what a user does (`click`, `hover`, `press`, `menu`, `wheel` by notches, `key`, `type`,
`away`), has the app tell the window something (`tell` an event, `says` what a running reply
reports), or, last, `wait`s so many milliseconds to hold a moment of what moves. In any other shot what moves
for good, such as a spinner, stands still on both sides. `"waits"` names what 1.x's page shows once
it has read what it opens with. In a workspace, `images` names samples of `pictures/shown.mjs` by the
hashes of a message's images, `$sample:<file>` stands for what a file of `pictures/samples` says, and
`$version` for the version both sides are built as. The largest workspaces, and the scenes over them, are
written by a script beside them, which leaves what was added to its scenes by hand. `"alone": true` is
for what 1.x left to its browser, as finding words: only the native side is drawn, to be looked at.

**Read aloud.** `src/shell_tests/keyboard.rs` goes through the whole window with Tab, and fails on a
control that says neither what it is nor what it is called, or takes the keyboard where nobody sees it.
`ALOUD=<folder> cargo test --lib every_window_read_aloud -- --ignored` writes down what assistive
technology reads, and the way of the keyboard, in every state the pictures of whole windows open. It
fails on a control that neither takes a press nor says that it cannot be used. `testing::silent` names
the texts a window draws that are told nowhere: hold an area to having none in each of its states, as
`viewers/tests/aloud.rs` and `context/tests/aloud.rs` do.

**Speed.** What a frame costs is held by checks that count and need no quiet computer.
`src/drawn_tests.rs` names the parts of the window each action draws anew: one more fails it. In every
test, each `settle` compares the window as it stands, kept parts and all, with the same window drawn
whole, its words too, so a part that missed what it shows fails where it is used. `compare.mjs` fails a shot whose
marks, drawn alone, leave other pixels than the whole window drawn again. `src/shell_tests/swaps.rs`
notes every frame from one place to the next: the first that shows a place is what it comes to, and is
drawn at most twice. A page that scrolls is made of parts that slide (`ui::sliding`), moved as they
were drawn; picture all scenes of a page after dividing it, since margins no longer collapse across
the edges of a part. `every_chat_opens` opens
every chat of a copy of an app's data and holds the slowest to a budget.
Milliseconds come from `scripts/native-speed.mjs` (the shell in a real window over real chats, a
part for each action, `--pages` for the pages over a fleet, `--profile` for where the thread was,
`--heap` for who holds the memory) and
`scripts/native-start.mjs` (the app from its process to its chats), and
`scripts/native-profile.mjs` reads their stacks. What they told and the rules drawn from it are in
[PERFORMANCE.md](../docs/PERFORMANCE.md), The native window. Reserve the computer for them.

**Real windows.** `scripts/native-web-smoke.mjs` runs `pictures/window` with what a user does sent
as the system sends it. `files` ends with a chat of videos (`plays.rs`): from the press to the first
new picture the window shows it allows 250 ms, on the play button, on the picture and on one just
scrolled back to, it wants a press to count that came before the video did, and nothing turning over
one that is there. `photo` tells how long a photo of 24 megapixels takes to show, and holds the
window's thread to leaving nothing waiting meanwhile. `pace` holds the window to the display: at 240 Hz
at most 1 frame of 100 late while text scrolls, a dialog blurs a 4K window or a theme changes, and 2
while visuals or videos come and go. Reserve the computer for it.

**macOS.** Nothing here has run on a Mac yet. The crate and the fork type-check for one from Windows,
with a clang and stand-in headers (`scripts/native-macos-check.mjs`), the menu bar, the Dock badge
and the updater among them; web content has no views there yet.

## Installers

`scripts/native-package.mjs` builds them with Tauri's bundler under 1.x's names, identity, feed and
key (`tauri.conf.json`), so each replaces the other in place and finds the other's updates. A QA
build needs an identifier, product name, `mainBinaryName` and key of its own, as
`scripts/native-updates-smoke.mjs` gives it: the installer closes every program of its own name.

A copy older than 1.5.10 that goes straight to 2.0 loses this device's settings, which only 1.5.10
moves out of WebView2's storage.
