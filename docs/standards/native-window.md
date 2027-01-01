# Drawing a part of the 2.0 window, and proving it

For whoever draws or changes something in `native/`. [native/README.md](../../native/README.md) says what is where and has the commands,
[native/SCREENS.md](../../native/SCREENS.md) how a screen gets its data. Why the window is made this way is in
[look-of-2.0.md](../decisions/look-of-2.0.md).

## The design is a page

`native/pictures/mock/page` is the design, a page that works: `test.html`, opened over any static server. What it shows is what the window looks like
and does, but where the owner asked for something else since: then the page's copy here gets the same, or, where it has no such thing, what the window
has is pictured alone. The design's own page on claude.ai is not kept up.

**Nothing may be lost on the way.** What a part did before it does after, in its new place. A part's logic, state and tests stay; what goes is what
drew it, with its pictures.

## Writing a part

- **Open the page's file that draws the part, and write the same tags, classes and attributes in the same order,** over the app's own data:

  ```rust
  el("div.row").class_if(on, "on").key(id.clone())
      .child(el("button")
          .child(print(&used.mark, 17., used.account))
          .child(el("span.name").child(title))
          .press(move |press, window, cx| …))      // the pointer, Enter, Space and assistive technology
      .children(can_archive.then(|| ib("archive", "Move to history").class("act").press(…)))
  ```

- `crate::kit` is all a part draws with: elements, icons, prints, menus, dialogs, fields, tabs. Read what it exports before you make a control.
- **Colors, sizes and spaces are never written in Rust.** They are the sheets' in `native/look`. What only the window has goes into `window.css`. A
  rule of the page's own sheets is changed only for what a browser and the window cannot do alike, with the reason beside it.
- **The page's words stay.** Names, titles and messages are the owner's choice after five rounds. What the page doesn't have is written as bare.
- **What a reader can arrange** is a value of `native/src/look/arranged.rs`, read by `cx.own()`. Customize has it once it is in
  `native/src/customize/choices.rs`, and the part it is of has to look so in its sample there as well (`native/src/customize/samples`).
- **Return `El` or `Vec<Child>`, not `AnyElement`.** What is `put` into an element is out of sight of `:has()` and `:nth-child()`, and so is a view of
  its own. Where a parent's look goes by a child's state, say it by a class of the parent.
- **Hundreds of small boxes alike,** as the squares of a run of tests, are one element (`El::boxes`), in the sheet's own sizes and colors. Each as an
  element of its own takes some 20 µs of every frame that draws it.
- An entity's outermost element needs a `.key` if it answers anything. A key is also the name by which tests find an element.

## Where the engine is not a browser

`native/markup` reads the sheets. A test holds what it doesn't know (`unread`) to nothing.

- `clip-path: circle()` is a round in the middle of its box, on whole pixels, so that a ring and its disc have one middle at every scale.
- A color that goes around (`conic-gradient`) glides with `transition: background`. In a browser that takes an `@property`.
- `rotate` turns a drawing, and of a box its line alone. What fills the box, its shadow and what is in it stay upright.
- What is zoomed as by a transform, as a workflow's graph, also says `--magnified`, or its letters stand otherwise in their lines.
- What begins or stops to pulse goes on from what shows of it, with `transition: opacity`. A page leaps.
- What has no `transition` leaves nothing to glide from: a color that changes at once now and glides from there later says `background-color 0s` now.
- An answer's paragraphs are drawn apart, each with what the sheet puts around all of them (`El::goes_on`). What stands before or after them all shows
  at the first or the last alone, but for what has a `top` and a `bottom`, as the line beside the work.
- A browser draws the points of a list by itself and cuts each line of a text with dots of its own. Here both take elements (`window.css`).

## Proving it

1. **Beside the design.** `node native/pictures/mock/dump.mjs native/pictures/mock/page artifacts/mock/studio all` has Edge draw the page at each of
   its places, once and again after a change to the page. `native/pictures/mock/again.sh all --sums` lays out the same places natively and compares
   the boxes, `native/pictures/mock/seen.sh` compares the pictures, and `all-looks.sh` does it for each look that was dumped. It leaves out the others
   and says nothing of it: for another look dump it into a folder of its name first, as
   `node native/pictures/mock/dump.mjs native/pictures/mock/page artifacts/mock/light all light` (the names are in `native/pictures/mock/looks.json`).
2. **The window itself.** `(cd native && cargo build --example pictures --features pictures)`, then
   `node native/pictures/mock/window.mjs <out> <place,…> [look] [size]` pictures the real window over the design's sample world. Look at both pictures
   at full size, in more than one look. A place that is missing is one line in `PLACES` there: where the window opens and what is pressed. What the
   sample world lacks is added in `world.mjs`, which writes `native/pictures/workspaces/world.json`.
3. **What it does** is held by tests in the part's own `tests`, which press, type and read as a user does.
4. **Over real chats,** of which no sample has everything. `scripts/native-preview`: `data.mjs` copies the owner's chats into a folder of the
   preview's own, `build.sh` builds it, `see.mjs` drives and pictures it on a desktop nobody sees. **What it shows is private:** it stays in
   `artifacts/preview`, is shown to nobody and copied nowhere. On such a desktop Usage's page Computer stays at "Reads this computer…": that is no
   fault.
5. **The owner's rules of a good interface** come over a new place, dialog or menu by themselves: `cargo test --lib rules::` goes to everything the
   window shows and presses each control. Before a push do that for what you changed, with `RULES_AT=<place>`, a minute or two for each place. What it
   says is mended. Where a rule has to give way, the element says `.may_…("why")`, and you name it at the end of your reply: it holds no change back.
   No letter's shape and no picture is seen there, so 1 and 2 stay.

What goes wrong with it:

- **"All match" can hide something.** Enlarge the places where one side is plain and the other draws something. A state that no place shows is checked
  by nothing: go through the states the sheet has (`.on`, `:hover`, `[disabled]`) and give each a place.
- The page's samples are short. An answer has one paragraph, a name three words. Picture the long ones too (`waiting`, `long`, `longruns`).
- Where the picture of a part and that of the whole window disagree, the whole window is right.
- Where both lay a part out alike to a 64th of a pixel and only the ink differs, it is a layer of the browser's own.
- **Visuals and screens are web content** made with the kit in `src/lib/kit`, which has the parts of the page's `made.js` under the same names.
  `node native/pictures/mock/samples.mjs <out>` pictures samples of it beside the page's.
