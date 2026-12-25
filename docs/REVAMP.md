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
  shadows, masks in cells, corners in steps, transitions, keyframes, container queries, zoom.
- `sheet.unread` names what it does not know, and a test holds it to nothing.
- `:has()` sees elements, not what stands in a view of its own. A state that a parent's look goes by is a
  class of the parent.
- What an entity of its own draws takes its look from where it stands: a kept view has to be drawn again
  as that changes (`kit::kept`).
- Text that is chosen, markdown and code are the app's own (`src/text`), set with the look's letters.
  Fields are GPUI Kit's, in the sheet's box.

## What differs from the page's sheets

| Rule | Why |
|---|---|
| `.tt-tab` has `max-width: 212px` | The layout library takes what is in a box for its largest size, where a browser takes its `flex-basis` |

## Decisions

Those of the design are in `artifacts/ui-revamp/DESIGN.md` of the checkout it was made in, and the
user's words on each round decide where the two differ. For the window:

- Scrollbars lie over what they scroll and take no room, so nothing moves as a list grows (the user
  dislikes what moves by itself).
- The device keeps the look under `agent-studio.look`, only what differs from the first one, beside the
  user's own looks and themes. The first start takes over what Settings → Appearance kept
  (`agent-studio.theme`, `agent-studio.appearance`), which stay as they are for 1.x.
- Artifacts, visuals and screens stay web content in the sandboxed views, drawn with the kit of the
  page (`made.js`, `made.css`).

## State

See the task list at the end of this file for what is done.

| Part | State |
|---|---|
| The engine (`native/markup`), its proof | done |
| Motion, scrolling, presses, kept parts | in progress |
| The look and the behavior as one arrangement | to do |
| The frame | to do |
| The areas | to do |
