# How the app looks

For whoever draws or changes something one sees. The rules an agent loads (`.claude/rules/page.md`, `native-drawing.md`) say how it is written, and
[native-window.md](native-window.md) how a part of 2.0 is drawn and proved. This page has what holds in both windows and on the phone, and how to
choose. The owner's own words on their app are in [taste.md](taste.md).

## What holds everywhere

- **Quiet around, readable inside.** Neutral surfaces, hairlines and one accent. What agents write is the strongest text on the screen.
- **One accent.** It marks the main action, what is chosen, the focus and a message on its way. A second thing in the accent beside it takes its
  meaning away.
- **Blue until done.** In 2.0, on the phone and in the kit of visuals and screens what runs is in the color of work (`--c-work`) and what is over in
  that of done (`--c-done`), never in the accent ([why](../decisions/green-look-and-wing.md)). Their user can change both, so neither is written as
  blue or green. In the list of chats they are `--row-work` and `--row-done`: the same two as they read on its ground, which can be dark beside a light
  page. A bar that says how far something has come is in the color of work to its end, and a list shows each step by how that stands.
- **A status color says a status,** and nothing else: done, waiting for you, failed, news. It is never there to look nice. More and less than usual
  are no status either: they are an orange and a blue in the charts, and usual is a gray that an hour without use never has.
- **How a chat stands, and its work, are the one exception:** 2.0 and the phone let their user pick a color for each state of a chat, so its row, its
  tab, its light and the steps of its work go by those (`native/src/look/ways.rs`, `src/lib/row-ways.ts`) and never by a token for a status. How a
  test or a check came out does go by one.
- **Who something is of has a color no theme changes:** each account, each line of models, each provider. So one is known again on every screen. An
  account's color fills its mark; a model's and a provider's only tint theirs. In a chart a color stays with its account or model whatever the filters
  show.
- **Text says what it says without the color:** names and amounts in a chart are in the text's own color, beside a mark.
- **Sizes.** 13 pixels for the window, 14 for what agents write. Nothing under 10, and 10 only for counts and badges. No small capitals, no letters
  set apart.
- **Shape.** Steps of 4 pixels. Controls are 32 high in the page and 30 in 2.0, and at least 44 for a finger, though they may look smaller.
- **One box, not a box in a box.** A card stands on the page. What is in it is parted by lines and room.
- **Icons are outlines** (Lucide), at their usual size and never filled to stress them. Take one that is clear as an outline: Stop is a square in a
  circle, since a bare square reads as an empty checkbox. The prints of the models are the one exception, and marks of the app itself.
- **A row that says one thing by an icon has one icon.** A new state takes its place in the order of the others and never a place beside them.

## Where a value comes from

| | 1.x's page and the phone | 2.0's window | Visuals and screens |
| --- | --- | --- | --- |
| Colors | `src/lib/theme.css`, the only place | The same file, read by `native/src/look/sheet.rs` | From the look of whoever reads it (`src/lib/frame-look.ts`) |
| Sizes, corners, letters | `theme.css`, times what the user chose | `native/src/look/vars.rs`, from the arrangement: `--fs`, `--chat-fs`, `--code-fs`, `--r1` to `--r4`, `--line`, `--row`, `--air` | the same |
| Shared parts | `src/lib/styles.css` | `native/look/*.css`; what only the window has in `window.css` | The kit (`kit.css`, `kit.js`), in 2.0 and on the phone. 1.x has none |

What a user changed is written over these, and only that. So whatever does not read a token ignores what they chose.

1.x's page is on the branch `development`. The phone's page and 2.0 are on `2.0`, and `src/` there is no longer 1.x's. What all of them need goes into
both branches.

**A new color** goes into `theme.css`, for the dark and for the light. If it depends on the background, the text or the accent it is worked out as
well, in `themeLook` (`src/lib/themes.ts`) and the same way in `native/src/look/themes.rs`: otherwise it is wrong in every theme but two. 2.0 names
each token in `tokens.rs`, and a test there fails on one it doesn't know. Then `UPDATE_NATIVE_LOOK=1 npx vitest run src/lib/native-look.test.ts`
writes down what the page makes of every theme, and `cargo test --lib look::` in `native/` holds 2.0 to it.

**A new built-in theme** is an entry of `presets` in `themes.ts`, with the palette as its author has it, and the same command brings it to 2.0. Tests
hold its text, controls and code readable and its named colors as they are named. Never change one that is there: people have it on.

**A new line of models** takes a print of its own ([why](../decisions/a-print-for-each-line-of-models.md)). Flat shapes on 64 units that fill the
square, in at most five colors, and an overlap is a path of its own: no ids, since a page holds any number of them. It goes into `ModelIcon.svelte`,
its colors (`--art-<line>-0` the ground) and its tint (`--model-<line>`) into `theme.css`, its name into `model-marks.ts` and into `ModelLine` of 2.0.
Then `node scripts/native-prints.mjs`, and for the look in pixels the design's `prints.js` and `theme.js` with `node scripts/native-kit.mjs`. Until
then the line shows its provider's sign. A color in the charts it gets only if that stays apart from all others for color-blind eyes too: Gemini's
lines share one for want of four that do.

**The app's own mark,** Wing ([why](../decisions/green-look-and-wing.md)), stands in `src/lib/brand-marks.json`, which the page, 2.0 and
`scripts/brand-icons.mjs` read. After a change let that script make every icon. The design's page has a copy, and a test fails where that differs. It
has four drawings: the smaller the icon, the wider the gaps between its parts.

## Lengths in the page (1.x and the phone)

The user chooses 11 to 20 pixels for the window, 11 to 28 for the chat and 9 to 24 for code, and nothing may be cut then. Write a length as what it
holds:

| It holds | Write |
| --- | --- |
| Text of the window, of the chat, code | a `--text-…` token, or pixels times `--text-scale`, `--chat-scale`, `--code-scale` |
| A control or an icon, a column or an indent that makes room for one | `--control-…`, or pixels times `--control-scale`. Icons grow by themselves: give one its usual size |
| A page or a dialog | pixels times `--page-scale`, which smaller text leaves at 1 |
| The width at which a row folds | a container query in `em`, so that larger text folds it as a narrower window would |
| A field on a phone | 16 pixels at least, or iOS zooms in as one taps it |
| Pictures, reply marks, the widths at which side panels dock | plain pixels |

- Code that counts pixels reads `textScale`, `controlScale` and `chatScale` of `appearance`.
- An icon beside the first of several lines is put where the two middles meet, since a line grows faster than an icon does: for a 15 pixel icon beside
  a line whose middle is 9.5 down, `calc(9.5px * var(--text-scale) - 7.5px * var(--control-scale))`. Its own zoom multiplies its margins too, so
  divide those by `--control-scale`.
- `.unscaled` keeps the app's sizes for what it holds, as a workflow's graph, whose cards stay where they were put. The graph zooms instead.
- Look at it with the largest text (20, 28 and 24 pixels) in a wide font, OpenDyslexic, and on a phone 360 wide.

In 2.0 lengths are the sheet's own, and `--fs` and its kin carry what the user chose.

## Which control

| For | Take |
| --- | --- |
| Two to four short choices worth seeing at once | A segmented choice. In 2.0 one with small pictures, if they differ in how something looks |
| More, or long ones | The app's own picker, with a field to search once the list can be long, and headings where there are kinds |
| An order from less to more, as Reasoning | A slider with a stop and a name for each. What lies past the scale and does more than one more step stands apart: a drag that overshoots stays before it, and one has to rest on it |
| A number | A stepper that also takes a typed one, or a slider where the exact value doesn't matter |
| On or off | A checkbox in the page, a switch in 2.0. In a bar an icon that is lit while on |
| Whole sections | Tabs of plain text over a line. A filter of one list is a segmented control. Neither is a pill |
| What cannot be undone | A question that names what goes, with a red button. What can be taken back is done at once, with Undo |
| An empty list | An icon of what it lists over one short line. A list that still loads has the line alone |

- A list opens where its button begins. Where the button ends its row and grows with the choice, it opens at the button's end, or it moves under the
  pointer.
- A dialog is drawn at the page's own level and never in a row or in something that folds: one that is hidden with it holds the whole window still,
  with nothing to close.
- Whatever floats lies over the page with a shadow. The page keeps its place under it.
- A button that did something says so where it is ("Copied") and goes back.

## Motion

Motion shows what happened. It takes some 120 ms for what answers the pointer, 180 for what comes and 260 for what slides, and nobody waits for it.

- **What appears fades and what is measured stays.** A chat keeps its reader's place by measuring, so a thing that grew as it came would move the
  text.
- **Rows don't move by themselves.** The page uses a row again for another chat, so what a chat does is drawn in a layer above the list. 2.0 knows
  each row by its chat: there, what gives way slides.
- **What was just written fades in, and a chat that opens is there at once.** What a running reply adds is followed, and never animated word by word.
- **Only what is live loops,** and for as long as it is. A compaction, a wait, a build, a watch each have a mark of their own, and without motion the
  same mark stands still and still says it.
- **A press gives a little** (0.93 for an icon, 0.97 for a button). Rows, entries of a menu and cards don't.
- **Off means off.** The system's wish for less motion holds in both windows and on the phone. In the page the global rule reaches styles alone: a
  script that moves something asks for it itself. In 2.0 Customize can turn motion off as well.

What motion costs, and why an icon never turns by itself, is in [performance.md](performance.md).

## What holds it

- `tests/appearance.spec.ts` in the page: every choice at every size, also on a phone. `tests/motion.spec.ts` and `tests/sidebar-motion.spec.ts`: what
  moves, and that nothing does where that is asked.
- `src/lib/themes.test.ts`: every theme readable, and so whatever somebody picks. `src/lib/style-selectors.test.ts`: no selector that searches the
  whole app.
- In 2.0 the pictures beside the design ([native-window.md](native-window.md)), `every_choice_changes_what_the_window_draws` in
  `native/src/customize/tests`, and `shell_tests/names.rs` for long names.
- In 2.0 `cargo test --lib rules::`: ten of the owner's rules of a good interface, over every place, dialog and menu the window has. Its head
  (`native/src/rules/mod.rs`) says what holds which rule and how an exception is written: on the element, with its reason.
  `node scripts/native-exceptions.mjs` lists them.
- `node scripts/appearance-native-smoke.mjs` for what only 1.x's real window shows: its color as it opens, zoom, this computer's fonts.
