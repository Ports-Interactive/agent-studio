# The revamp of the native window

Requested on 2026-12-24, after five rounds on its design: "You can implement it from a worktree based
on the 2.0 branch now. Ensure to make it 1:1 with the artifact (of course fixing anything you find in
the path, it's a custom build of gpui, so build anything that is missing)".

The design is a page that works: the artifact "Agent Studio revamp", whose own files are kept here as
the reference (`native/pictures/mock/page/`). It has a world of its own, made up, over which every
place, dialog, menu and state can be opened. What it shows is what the window comes to look like and
how it behaves; the window shows it over the user's own data and loses nothing of what 2.0 does today.

## How the window is drawn

The page's own stylesheets draw the window. `native/look/*.css` are the page's six sheets, changed only
where [what differs](#what-differs-from-the-pages-sheets) says so, and `native/markup` lays elements out
and colors them by those rules, with GPUI drawing the boxes, letters and pictures:

```rust
el("div.row.on")
    .child(el("button").child(print(&model, 17.)).child(el("span.name").child(title)))
    .child(light(state))
```

So a view of the window is a template of the page written in Rust: the same tags, classes and
attributes, in the same order, over real data. Colors, sizes and spaces are never written in Rust; what
a look changes (theme, letters, corners, lines, density, the look drawn in pixels) are values and
attributes of the root element, `.as`, and reach everything at once.

`native/pictures/mock` proves it: `dump.mjs` writes what Edge makes of the page at each of its places,
`native/markup/examples/shoot.rs` lays the same elements out natively, and `compare.mjs` and
`pictures.mjs` set the two side by side. On 2026-12-24, in all eight looks, 99.6% of 171,000 elements
lie within half a pixel of Edge's and on average 0.3% of a picture's pixels differ. What is left is the
page's letters, which has no italics of its own, and pictures of pages at a quarter of their size.

```bash
node native/pictures/mock/dump.mjs native/pictures/mock/page artifacts/mock/studio   # once, and per look
native/pictures/mock/again.sh all --sums                 # builds, draws and compares the boxes
native/pictures/mock/seen.sh artifacts/mock/studio       # and the pictures
native/pictures/mock/all-looks.sh                        # every look that was dumped
```

### What the engine does and does not

- Selectors, `:is :not :has :nth-* :empty`, states, `::before ::after ::placeholder`, `var()`, `calc()`
  with shares and pixels, `color-mix`, grid, flex, blocks, text in lines with boxes among it, gradients,
  shadows, masks in cells, corners in steps, transitions, keyframes, container queries, zoom. What is
  zoomed as a transform would, as a workflow's graph is, also says `--magnified`: its letters then stand
  in their lines as they did before.
- `clip-path: circle()` is a round in the middle of a box, whose own place stays still while the round grows or
  shrinks. At rest it leaves whole pixels of the display free at either side, as many at each, and a ring lies on whole
  pixels as boxes do: so both are sharp and have one middle at any scale, wherever a line of the list begins. Colors that
  go around (`conic-gradient`) glide to their places with `transition: background`, for which a page needs an
  `@property`. In the look drawn in pixels a ring is whole pixels.
- `rotate` turns a drawing, and of a box its line alone, as the check mark of a ticked option is two sides of one. What
  fills a turned box, its shadows and what is in it stay upright.
- With `transition: opacity` what stops pulsing goes on from what shows of it by then, as in a browser, and so does what
  begins to, which a page has leap to its animation.
- `sheet.unread` names what it does not know, and a test holds it to nothing.
- `:has()` and `:nth-child()` see elements, not what stands in a view of its own. A state that a parent's
  look goes by is a class of the parent.
- An element whose children the chat's column draws apart, as the paragraphs of an answer, is drawn around each of them
  (`El::goes_on`). What its sheet puts before or after them stands where it begins or ends alone, but for what runs along
  all of it, by a `top` and a `bottom`, as the line beside the work does: every part has as much of that. The page's
  samples have one paragraph each, so `node native/pictures/mock/window.mjs <out> waiting` pictures an answer of several.
- What an entity of its own draws takes its look from where it stands: a kept view has to be drawn again
  as that changes (`kit::kept`, `kit::kept_but_for`, `kit::sliding`, which see to it).
- Text is told to assistive technology wherever it stands, unless what it is in is called by it: a button, a
  heading, a cell. What has a `title` or `says` is told of by that.
- Text that is chosen, markdown and code are the app's own (`src/text`), set with the look's letters.

## How a part of the window is written

A part is the page's template in Rust, over the app's own data: open the page's file that draws it, and
write the same tags, classes and attributes in the same order. `crate::kit` is all it draws with.

```rust
use crate::kit::{el, ib, icon, print, meter, tabs, switch, opt, pick, Choice, item, menu, dialog, …};

el("div.row").class_if(on, "on").attr("data-part", "row").key(id.clone())
    .child(
        el("button")
            .child(print(&used.mark, 17., used.account))
            .child(el("span.name").child(el("span").child(title)))
            .press(move |press, window, cx| …),      // the pointer, Enter, Space and assistive technology
    )
    .children(can_archive.then(|| ib("archive", "Move to history").class("act").press(…)))
```

- **`El`** (`native/markup/src/el.rs`): `.class` `.class_if` `.attr` `.attr_if` `.style("width:12px")` (as a
  page's `style`) `.own("--left", "40%")` `.checked` `.disabled` `.key` (what it is known by from frame to
  frame, and the name tests find it by) `.comes_out(wide)` (how wide it is laid out, where a rule of `@container` goes by
  that and it is known) `.child` `.children` `.put(element or entity)` `.press` `.pointed` (a
  press of the pointer alone) `.tab(false)` `.role` `.says` `.title` (the tooltip) `.pressed` `.selected`
  `.ticked` `.expanded` `.lies(|bounds, window, cx|)` `.still` `.beneath` `.rows` `.thumb` `.hint`, and every
  method of GPUI's interactive elements (`.on_mouse_down`, `.on_key_down`, `.occlude`, `.track_focus`, …).
- Children are `El`s, text, or anything of GPUI (`put`). What is `put` is not seen by `:has` and the like,
  so a part returns `El` or `Vec<Child>` rather than an `AnyElement`. An entity's own outermost element
  needs a `.key` if it answers anything.
- `kit::icon(name, size)` has the page's 182 icons in lines and in pixels, and falls back to
  `native/assets/icons`. `kit::print(&ModelMark, size, account color)`. `kit::css(color)` writes a color.
- `kit::slides(name, id, width, of, Self::part, window, cx)` is a part of a page that scrolls, moved as it was
  drawn and drawn again only as what it reads or `of` changes; `slides_but_for` where the page that scrolls and
  the part are one entity. It is made as it is laid out, so a rule of `@container` reaches it.
- `kit::scrolled(id, el, window, cx)` scrolls an element whose sheet says `overflow: auto`;
  `scrolled_by` with a handle of one's own; `sideways`.
- `kit::field(&InputState, label)`, `kit::area(&TextareaState, label, rows)`, and `typed`/`typed_area` for a
  box of one's own.
- `kit::tabs(label, &chosen, list, press)` are names of which one is chosen. In a head they are
  `tabs_within(id, …)`, since that can be too narrow for them: they scroll there, and the one chosen comes into view.
- `kit::menu(kind, press).label(…).open(|window, cx| vec![item("Rename").icon("pencil").press(…).into(), …])`,
  `menu_here(kind, position)` for a right click. `kind` is the class `m-kind`.
- `kit::dialog(id, title).size("small").on_close(…).child(…).foot(cancel(…)).foot(go("Save").press(…))`,
  drawn by `.draw(window, cx)` in the `render` of an entity that `kit::open_dialog(id, view, …)` opened;
  `kit::sure("Delete?", "Delete").danger().text(…).ask(run, window, cx)` for a question.
- `kit::tell("Copied.", cx)`, `kit::tell_with(text, "Undo", run, cx)`.
- `cx.own()` is the arrangement (`look/arranged.rs`): how a part looks and what it does goes by it
  (`own.chat.work`, `own.acts.follow`, …). `look::set("chat.width", "wide", cx)` changes one value,
  `look::change`, and `look::begin` with `look::drift` while something is dragged; all of it can be undone.
- `look::chosen(cx)` is the reader's own arrangement, whatever `cx.own()` shows in its place while "Hold for the
  original" is held. `look::learn` has it be as something else keeps it, which Undo does not take back, and
  `look::on_change` hears of every change.
- What the picker of Customize can choose is told by `customize::part(el, "row", customize::of(&id), on)`: which
  part (`PARTS` in `customize/choices.rs`), which of several, and whether it is the one that shows. A bar whose
  buttons its reader arranges is drawn by `customize::bar(Bar::Head, buttons, cx)`, each button under its name
  in `customize/bars.rs`, or none where it has nothing to do. `customize::{Looks, keep_look, copy_look, paste}`
  are the looks, for Settings as well.
- The page's words stay: names, titles and messages are the user's own choice after five rounds. Where the
  app has something the page has not, it is written in the same bare way, or left out of sight where the
  page's table of places (`WHERE` in the artifact's `places.js`, copied below) says so.
- Nothing is lost: what a part does today it does after. Its logic, its state and its tests stay; what
  goes is what draws it. Delete old drawing code nothing uses any more, with its pictures and scenes.
- A rule of a sheet is changed only for what a browser and the window cannot do alike, and noted in
  [what differs](#what-differs-from-the-pages-sheets). What only the window has goes into
  `native/look/window.css`.
- Colors, sizes and spaces are never written in Rust. `cx.look()` (1.x's tokens) is for what is not drawn
  with elements yet.

## The frame

`shell.rs` lays the window out, `frame/` holds what stands where, `Nav` (`model/nav.rs`) which place shows.

- `Place`: `NewChat`, `Chat(id)`, `Now`, `Usage`, `Settings`, `Workflow(id)`, `Screen`. The accounts and
  computers are a page of Settings (`frame::go_setting("accounts", cx)`). `nav.go(place)` shows one in the tab that shows,
  whose room it takes, `nav.go_as(place, How { apart: true }, cx)` in one of its own, `nav.used(cx)` says that
  something was done there, by which its tab stays where places are looked into in passing,
  `nav.becomes(place, cx)` turns a new chat's tab into the chat's, `nav.turns(place, cx)` shows another face of
  what the tab holds, as a workflow does with the chat that makes it. `Tab::stays` says which give their room.
- `frame::go(place, apart, cx)`, `frame::go_usage("costs", cx)`, `frame::go_setting("agents", cx)`,
  `frame::customize("messages", cx)`.
- `cx.model().frame` (`Frame`): `panel(chat, cx)`, `change_panel`, `shows_panel`, `naming`, `sheet`, `drawer`,
  `deep`, `edit`, `picking`, `usage`, `setting`. `frame::show_in_panel(Tab::Work, Some(At::of("agent", id)), cx)`
  opens the side panel on something; `At::kind` names what stands in it (`time`, `context`, `limits`,
  `agent`, `reads`, `file`, `visual`, `result`, `pr`; `reply` and `memories` name the reply whose changes
  show). `panels::open(&chat, Beside::…, cx)` opens a page, a file or a sub-agent by its message.
- `Fit::of(window)`: `phone()` below 640, `slim()` below 900. `frame::lay(window, cx)` tells how wide the
  sidebar, the right side and the page are before they are laid out; `frame::page_wide`. The right side is as wide
  as what it shows was made (`Panel::size`): what a reply made, by `At::is_made`, or all else. The panel of a
  workflow is as wide as `workflows::panel_wide` says, beside its graph and over it, and what lies in it goes by
  that: its settings, and the chat, whose page is then none of its own.
- What is gone to shows once it can be seen, and what was there stands until then (`Shown::turn`). A frame stands
  only in the room it was drawn in, so what takes room beside a place goes by `nav.on_screen()` and not by
  `nav.place()`, as the side panel does.
- `frame::keys`: what each key does and how it is written (`keys::of(Does::New, cx)`).
- `frame::window_keys(window)` are the window's own buttons, at the end of whatever is topmost: the tabs, or without
  those the head of the page or of the side panel. Each is as wide as Windows has it and the last ends in the very corner
  of what they stand in, so what stands beside them in a head gives way, and what has no room there goes out at the other
  side. What lies over a head they end has its own, and those beneath are out of sight (`.covered` of the sheet).
- `sidebar::light_of(id, cx)` is a chat's one light, `sidebar::used(&row, &row, cx)` its print and account.
- A page draws `el("div.view")` with its `header.head` and what is under it.

## What differs from the page's sheets

| Rule                                                                       | Why                                                                                                    |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `.news > li`, `.d-list > li` have a `::before` of their own (`window.css`) | A browser draws the points of a list by itself                                                         |
| `.mx-row` has as many columns as there are computers (`--n`, `window.css`) | The page has its three                                                                                 |
| Each line of a `.w-code` is an element of its own (`window.css`)           | A browser cuts each line of a text with an ellipsis of its own, the window only the text               |
| `.mp[aria-checked]` has no `z-index` (`window.css`)                        | The page raises the part chosen on its drawing: the sidebar then takes the presses of those within it  |

## Decisions

Those of the design are in `artifacts/ui-revamp/DESIGN.md` of the checkout it was made in, and the
user's words on each round decide where the two differ. For the window:

- Scrollbars lie over what they scroll and take no room, so nothing moves as a list grows (the user
  dislikes what moves by itself). An edge that is dragged leaves their thumbs free: it takes one pixel of the part at its left and
  five of that at its right, with its line where it was (2026-12-27: it had lain over both by five, and so over two
  thirds of a bar). The page's copy here does the same (`parts.css`, `flows.css`).
- The device keeps the look under `agent-studio.look`, only what differs from the first one, beside the
  user's own looks and themes. The first start takes over what Settings → Appearance kept
  (`agent-studio.theme`, `agent-studio.appearance`), which stay as they are for 1.x.
- The marks of chats are the user's own choice (2026-12-26: "I don't like the finished/waiting being a white dot"), made on
  a page that had them all in a live list: "For finished: a blue disc, for the waiting: the grey dot, for the working: I
  think you can go with the steps one and remove the steps text, make an animation when going from no steps to steps +
  when the steps grows and when the steps proceed". The page's copy here has them since, and the light and the time of a
  chat under another in its chat's columns, where it had them one and four pixels further right. A wait whose end is
  known, as a usage limit's, keeps the slice they chose earlier. What waits in the middle of its plan has the ring of its
  steps as well, in grey (asked for later that day), and so has its tile in Now the bar. The steps are the chat's, as in
  the design, and not its last reply's: a turn its agent begins by itself, or after a limit, goes on with those before it
  (asked for on 2026-12-27: "Can you keep showing the current steps of the tasks on the inbox while they're waiting?").
- A chat that works steps back, and one whose turn is its reader's stands out (asked for on 2026-12-27: "simply the running
  chats becoming gray while the finished ones turn white (text)"), picked from a page that drew several ways over their own
  list: grey names with faded icons while chats work, white ones until they run again, and rows in the color of their light
  until what they are about was seen. History has none of it. The design had one grey for all. How grey, the icons and the colors are choices of
  Customize ("Grey at work", "Faded icons at work", "Colored rows"). The tabs above stay as they were. The page's copy
  here does the same (`app.css`, `side.js`, `look.js`).
- The message box is Tall from the start, with room for three lines (asked for on 2026-12-26: "Make the tall chat box the
  default style"), where the design began with Card. The page's copy here begins so too (`look.js`), so that the two are
  still pictured alike. A look that names no shape of its own follows: all but Terminal, which has Line.
- Templates stands beside the + of the message box from the start, and in its menu as before (asked for on 2026-12-28:
  "Show the template button by default (rather than being under the + button only)"), where the design has + alone. The
  page's copy here has it too (`look.js`). Every look follows but As in 2.0, which has it among buttons of its own.
- A chat opens in the tab that shows, and so does a new one or a page, whatever was done there (asked for on 2026-12-26:
  "Instead of opening many tabs by default everytime I create or open a new chat, can you "resuse"/swap in place the tab by
  default?"). The design looked into chats in one passing tab, which stayed once something was sent in it, so that each
  chat worked in left a tab. That is a choice of Customize still ("A press in the list": The same tab, One passing tab, A
  tab each). A tab of its own is asked for with Ctrl, the middle button, "Open in a tab" or the + beside the tabs, New tab
  by its name now. One that is kept open from its menu gives its room to none and shows a pin, and the same entry lets go of
  it. A page that took a chat's room gives it back as it closes. The page's copy here does the same (`side.js`).
- The tabs above are as wide as one another by the room and their number alone, 212 px at most and 120 at least (asked for
  on 2026-12-27: "Can you make the tabs width fixed so it doesn't grow up while I'm writing a draft (it can reduce in size
  when creating new tabs, so it can fit (until a limit), passing the limit we have to handle this in some way, give some
  proposals on an artifact)"). The design let their names say how wide all of them were together, so that a draft moved
  every tab with each letter. Of five ways drawn for those that have no room, the user picked the first, and the 120 px:
  the wheel moves them, each end counts those out of sight there and lists them by name, and the + stays in sight. Under
  150 px a light lies on its mark, as in the rail, and after the pointer closed one the others keep their width until it
  leaves, so that the next has its × there. The page's copy here does the same (`side.js`).
- An artifact has a size of its own beside its chat (asked for on 2026-12-26: "Can you separate the width of the artifact
  and the details panel on the right rather than them having shared width"), where the design had one for all that stands
  there. A visual and a file a reply showed share it, since they are looked at as an artifact is. The tabs and what they
  tell, a sub-agent's work and a pull request among it, and the settings of a workflow's step keep the other. Below the
  page the same holds for their heights. Both begin with what the panel had. The page's copy here does the same
  (`side.js`).
- An artifact opens beside its chat each time its agent makes or changes one, also once its reader closed the side
  panel (reported on 2026-12-27: "I noticed artifacts don't reopen automatically if I close them previously, but the
  agent updates or create a new one"), where the design left a panel closed once closed for good. What its reader opened
  in the panel themselves stays as in the design, for as long as it is open. The page's copy here does the same
  (`sim.js`).
- A reply that ended shows no cards of the chats it started (asked for on 2026-12-26: "Can you stop showing the spawned
  subchats cards at the bottom of the agent reply (on the finished)?"), where the design had them below the answer with
  what the reply made. Its Work history says that it started them, and the side panel's Work lists them. The page's copy
  here has none below the answer either (`chat.js`).
- A reply that ends shows its answer from where it begins, as on the page (`settle` in `history.js`), also where nobody
  had seen it before or it stood out of sight (asked for on 2026-12-27: "instead of scrolling to the bottom of the agent
  reply, scroll it to the top (since I'll read top to bottom)"). Unlike the page the window then offers the way to the
  end, leaves its reader there whatever comes after it, and goes to one that turns out longer than it was.
- A chat whose reply ended while one its agent started works for it waits, on its row and in Now, and says for whom
  ("Waits for Review"), as one that a monitor watches does. The page has no such state: there the agent waits itself.
- Now keeps a chat its user has read, in a group **Read** beneath Finished, until it goes to History (reported on
  2026-12-27: "I noticed that chats that I had read but still active doesn't show up on the inbox anymore, can you fix
  that?"), where the design let go of it as it was opened. All of Chats that has nothing new is there, whatever became of
  it, in the order of the list, each a small card with Move to history. Finished and its number still tell what is new
  alone, as the lights of the sidebar's line do. The page's copy here does the same (`pages.js`).
- History has no field of its own that finds in it (asked for on 2026-12-28: "Can you remove the "find in history" search
  bar?"), where the design had one on top: Ctrl K finds the chats there by the same words, and by their model and account.
  The page's copy here has none either (`side.js`, `parts.css`).
- Snoozed, on top of History, holds the chats that are back since the last start of the app beside those that wait for
  the next one, and pinned ones too. The page has only those that wait, so that after a start nothing in its History says
  which chats were snoozed.
- A chat that stands out of its folder, under Back again, Snoozed or Pinned, says at the end of its row which that is,
  with its icon, and with that alone in a narrow list. The page says it nowhere there.
- Back again and Snoozed stand by project, as the folders do, and the first chat of each alone names it, under a line
  that parts it from those before. The user picked that of four ways drawn for them on 2026-12-26. The page has them as
  they were snoozed.
- Snoozed stands on the same rounded ground as Back again (asked for on 2026-12-27: "For snoozed chats in the history
  also show the background like they do on the chats view"): one box from its heading to its last row, however many of
  them show, and none but its heading while it is folded. The page's copy here does the same (`side.js`, `parts.css`).
- A workflow's graph is arranged as the page arranges its samples and goes on from there for what those have not:
  branches with room for all they lead to, lines past several rows, loops in loops, and hundreds of steps
  (`native/src/workflows/graph/lay.rs`).
- What an agent looked at shows beneath the line that says so: the pictures small and side by side, each called by its
  file where there are several, and whole in what the line opens to. The page's sample has no picture an agent looked at,
  so nothing there tells how one shows; `node native/pictures/mock/window.mjs <out> saw,sawone,sawlist,sawlook` pictures
  the window's own.
- A command that only reads is a read, a search, a list or a check of Git, and its row says what it looked at in place
  of the command (asked for on 2026-12-26: "I noticed many chats are actually read but show as command"). The page's
  sample has only reads by a tool, whose row this follows; what it had not is in `window.css`: the names of files among
  their lines and folders (`.st-read`), and a fifth part of a reply's time (`.t5`, `--time-reading`), beside the four of
  its bars. `node native/pictures/mock/window.mjs <out> reads,read,readall,readtime` pictures them.
- A compaction of a chat at rest is a row of its own beneath the last reply, and the line over the message box, with the
  reply Time and cost opens at, stays that reply's (reported on 2026-12-27: "after the agent automatically compacts it
  "loses" the time usage of the last round"). In the page's sample a chat is compacted within a reply alone, so
  `node native/pictures/mock/window.mjs <out> compacted,compactedtime` pictures it.
- A message of another chat that came while the agent worked is a line of its work, under the envelope the page gives one
  that came, and what the agent sent has the arrow the page gives that, there and in the side panel's Messages with other
  chats, which holds both as the page's does (2026-12-27), those sent with Claude Code's own SendMessage by what their
  agent summed them up as. The page's sample hears from others only between replies, so
  `node native/pictures/mock/window.mjs <out> mails` pictures them.
- The window's own buttons are 46 pixels wide each, as Windows has them and 1.x had (asked for on 2026-12-27: "Can you
  give a proper width to the top window buttons?"), and reach the corner of what they stand in. The design had drawn
  their icons 27 apart, and the window took that for the width of what one presses. The page's copy here has them as far
  apart (`app.css`), and none in a window under 640 pixels, where it stands for a phone. Without tabs above they stand in the head of the side panel, where its own tabs draw together, leave
  out how much each holds and then scroll.
- Under the pointer a rounded square shows in the middle of each of them, 30 pixels as that of every button which is an
  icon, red for the last (asked for on 2026-12-27: "Can you make the hover effect in a "squared" shape, centered and
  rounded?"), where Windows and 1.x light all of it. A press still counts on the whole button, to its corner, and the
  ring of the keyboard goes around the square.
- The skills a reply used and the memories it wrote stand by name on a line of their own under the reply, and the side
  panel had a tab for them, Memory (asked for on 2026-12-27; "1B, 2C, 3B" of the ways drawn over the user's own replies
  with this page's window, https://claude.ai/artifact/S1iDmu9k99SCtKSgUjuYSX, private). No reply of its world used any:
  `node native/pictures/mock/window.mjs <out> knew,knewread,knewmemory,knewskill,knewedit` pictures the window's own
  (`knew.mjs`).
- That tab and the page Context became one, Context: how full the chat's context was along its replies or as areas, what
  the chat used as pages or along the replies, one of these opened where the chat is, the line it compacts at and what
  that would leave (asked for on 2026-12-28; "1B as the main, but also 1A", "2A as the main view, but […] also […] 2B",
  "3C if the page itself have the 3A body", "4B, I like 4C for the compact now button" of the ways drawn over four of the
  user's own chats with this page's window, https://claude.ai/artifact/FVWUR8RSX3aejNZxY8nB8P, private). Its sheet is
  `native/look/holds.css`, and the page's copy here has the tab with what the page Context held: what the window shows is
  pictured alone, with `holds` and the other places of `holds.mjs` (`.claude/rules/chat-context.md`). 2C of the same, the
  web of memories whose dots are taken along, is a view of Usage's tab Context (`contextweb`).
- Usage has a fifth tab, Context, with all that a computer's agents are told (asked for on 2026-12-27; "1A" with 1B and
  1C, "2B" with parts of 2A and 2C, 3B and 3C, and 4B of the ways drawn over the user's own files with this page's window,
  https://claude.ai/artifact/1yY7TSsHJkHGaJPBPQku9N, private). The page's copy here has none of it: its rules are in
  `native/look/context.css` alone, and `node native/pictures/mock/window.mjs <out>` with the names `context.mjs` has, as
  `context,contexttable,contextmap,contextone,contexttidy,contextprop`, pictures the window's own.
- A chat a stop cut off ends in a card, a command that waits for a PowerShell which does not start has one below it, and
  the restart of the computer is a dialog (asked for on 2026-12-28; "1E", "2B" and "3C" of the ways drawn with this
  page's window, https://claude.ai/artifact/7xKw9iX48Ba8y9n9HkwkiF, private). The page's copy here has none of it: its
  rules are in `native/look/window.css` alone, and `node native/pictures/mock/window.mjs <out>
  cut,cuttwice,savedcut,wenton,cutnow,hangs,hangsnow,restarts,restartslater` pictures the window's own (`stopped.mjs`).
- What says how long something took keeps its room at the end of its line (reported on 2026-12-27: "I noticed these cases
  where the time doesn't has space on the right and it gets stretched"). In the page the name of a step keeps all of its
  width, beside which the time broke into its letters, or left the chat. In the heading of a step what that came to gives
  way first, then its name. In a line of the work the command or the path does, then how that did against the last time,
  then what it was for. Of two texts either of which can be long, as a chat's title and what it does, each has half of the
  room at least. In the head of a chat its branch goes first, then its project,
  then its title, each only once nothing is left of the one before, where the page has all three lose letters at once.
  The page's sample has short names alone, so `node native/pictures/mock/window.mjs <out> long,longruns` pictures the
  window's own.
- Artifacts, visuals and screens stay web content in the sandboxed views, drawn with the kit of the
  page (`made.js`, `made.css`).

## The proof of a part

- `node native/pictures/mock/dump.mjs native/pictures/mock/page artifacts/mock/studio all` has Edge draw the
  page at each of its places (`PLACES` there): `artifacts/mock/studio/<place>.page.png` is its picture and
  `<place>.json` where each element lies. The page itself opens in a browser too:
  `native/pictures/mock/page/test.html`, over any static server.
- `native/pictures/workspaces/world.json` is the page's sample world as a workspace of the app
  (`node native/pictures/mock/world.mjs` writes it; say there what a part needs that it does not hold yet).
- `node native/pictures/mock/window.mjs <out> <place,…> [look] [size]` pictures the real window over that world
  at the same places, with the `pictures` example as it was built last
  (`cargo build --example pictures --features pictures`). Look at both pictures at full size. A place that is
  not in `PLACES` of `window.mjs` is one line there: where the window opens and what is pressed.
- Screens and visuals are web content made with the kit of `src/lib/kit` (docs/SCREENS.md, The kit), which has the
  parts of the page's `made.js` and `made.css` under the same names. `node native/pictures/mock/samples.mjs <out>` pictures
  the samples made with it (`native/pictures/samples/{road,parts,late}.html`), in the views' page as the window holds
  it, beside the same of the design's page, in as many looks as are named.
- **"All match" can still hide something.** Enlarge the places where one side is plain and the other draws something. A state that no place shows
  is checked by nothing: go through the states its sheet has (`.on`, `:hover`, `[disabled]`) and give each a place. Where a picture of one part
  and that of the whole window disagree, the whole window is right. If both lay a part out alike to a 64th of a pixel and only the ink
  differs, it is a layer of the browser's own.
- What a part does is held by tests in `src/<part>/tests`, which press, type and read as a user does
  (`src/testing.rs`). `pictures/window` drives a real window on a desktop that is never shown.

- `scripts/native-preview` looks at the window over the user's own chats, of which no sample has everything: `data.mjs`
  copies them into a preview's own folder (never the installed app's), `build.sh` builds that preview, and
  `node scripts/native-preview/see.mjs <folder> step …` drives it on a desktop nobody sees and pictures it. What it
  shows is private: it stays in `artifacts/preview`, is shown to nobody and copied nowhere. What only a window on the
  user's own desktop reads (Usage, Computer) says that it reads there.

## Where each part is

| Area                     | The page's files                                            | The window's files                                                                                                                                   |
| ------------------------ | ----------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Sidebar, tabs, frame     | `side.js`, `pages.js` (App, Palette)                        | `frame/`, `shell/`, `sidebar/`, `palette.rs`                                                                                                         |
| Chat                     | `chat.js` (Chat, its cards), `history.js`, `side.js` (Head) | `chat/`, `work/`, `questions/`, `text/`                                                                                                              |
| Message box and new chat | `chat.js` (Composer, engine, limits, Start), `dialogs.js`   | `composer/`, `worktrees/`, `comparisons/`, `chat/start.rs`, `chat/folders/`                                                                          |
| Side panel               | `panel.js`                                                  | `panel/`, `panels/`, `viewers/`, `context/`, `usage/time/`, `usage/panel/`                                                                           |
| Usage, Settings, Now     | `pages.js`, `dialogs.js` (accounts, computers)              | `now/`, `usage/page/`, `usage/cost/`, `resources/`, `reservations/page.rs`, `settings/`, `connections/`, `administration/`, `history/import_dialog/` |
| Customize                | `studio.js`, `look.js`                                      | `customize/`, `look/`                                                                                                                                |
| Workflows and screens    | `flows.js`, `steps.js`, `screens.js`, `made.js`             | `workflows/`, `screens/`, `native/web/`                                                                                                              |

`chat/story/` is the readable history over what replies record, in every mode of Customize, and `chat/column/` keeps the
chat tied to its end. Of the side panel `panel/` holds the tabs and what opens inside, `panels/` the pages, files and
sub-agents of each chat, and `viewers/` what replies show: small in the chat, beside it and as large as the window.
Where each of today's features went is in [REVAMP-WHERE.md](REVAMP-WHERE.md).

## What is left of the page

All else of it is built (2026-12-25).

- **What the core cannot do yet, of a workflow's settings:** the exit codes that count as done, a worktree for each
  step, limits of money and of time, "Reached when" and "Asks you" of a goal, waiting for a usage limit, and "On the
  phone too".
- **What nothing tells:** how far a working chat or a running check is, and what four parts the context is made of.
- **What the relay must have first:** the phones and browsers in the settings of a desktop, with their alerts, and the
  end of one task of a reply on another computer. Both are built, and work once the relay runs this version.
- **The Viewer** is 1.x's web app, which keeps its look.

The window also has what the page has no place for, since nothing of today's may be lost: Stop while a question is
open, 5-hour limits beside the weekly ones, costs per hour worked, the prompt a reply was sent with, and the computer's
meters in full on the row of the sidebar's foot or above it.
