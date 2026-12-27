# Design system

Agent Studio's interface is built from one set of semantic design tokens in
`src/lib/theme.css`, shared primitives in `src/lib/styles.css`, and component styles that read
only those tokens. Raw colors belong in `theme.css`; components never hard-code hex, `rgb()` or
named colors, so every surface follows the selected theme.

## Principles

- **Quiet chrome, readable content.** Neutral graphite surfaces, hairline borders and a single
  lime accent. Chat prose is the most prominent text on screen.
- **One accent.** `--accent` marks the primary action, selection, focus and live state. Status
  colors (success, warning, danger, info) are reserved for meaning, never decoration.
- **Readable sizes.** UI text is 12–13px, prose 14px. Nothing is smaller than 10px, and 10px is
  only for counts and badges. No uppercase letter-spaced labels. The user can choose other sizes,
  so write a size as a token, or as pixels times its scale (below).
- **Consistent geometry.** A 4px spacing rhythm, radii from `--radius-xs` to `--radius-2xl`, and
  32px default controls (44px touch targets on phones).
- **Motion is feedback.** Hover and state transitions use `--duration-fast`; overlays (dialogs
  and their backdrops, popovers, menus, docked panels) fade in with opacity only, so measured
  layout never moves during an animation. What appears in a chat fades in with opacity only too,
  since the chat measures its content to keep its place: a message, the reply it starts or a
  steer written in the last 1.5 seconds (`fresh` in `MessageView.svelte`, so a chat's messages
  show at once when it opens), a question as Claude writes it, an opened disclosure's content
  and a reply footer panel. In the composer, the send button's glyph fades in as the button turns
  into Stop and back, and Steer as a reply starts. A page, sidebar tab or mode fades its view in
  when chosen, and a new chat's welcome rises 6px; sidebar rows never animate on their own, since
  they are reused in place as chats reorder (2.0's window knows each by its chat: what has to give way
  there slides over `--duration`, and what came fades in), so what they show of agents at work moves
  apart from them: a message one chat sends another is drawn as a wire in a layer above the list
  (`MessageFlights.svelte`), and a live mark loops only while its state lasts, as a compaction's, a
  monitor's, a waiting hourglass's, a measuring gauge's and a build's hammer do
  (`src/lib/sidebar-motion.ts`). Both
  move only while the root element has the `sidebar-motion` class, which Sidebar animations in
  Settings → Appearance takes off (requested 2026-12-07); the marks then stand as they do with
  motion reduced, and a message's envelope shows without its wire. What loops is an HTML box with
  the icon inside, never the `svg` element or a part of it, which the browser would move on the
  window's own thread at every frame of the display ([PERFORMANCE.md](PERFORMANCE.md)):
  `Spinner.svelte` for anything under way. Compact buttons give a little
  while pressed, through the `scale` property so their own transforms stay (0.93 for icon buttons,
  0.97 for text buttons; never rows, menu items or cards). Another theme crosses over through a
  view transition. A running reply's calls enter, fold into their group and slide into place with
  `--duration-slow`, animating only opacity and transforms: layout changes at once and the
  animation plays over it. Sending a message from the end of a chat glides the conversation to it,
  while following streamed output stays instant. The global reduced-motion rule stops CSS
  animations of elements and their `::before` and `::after`; other pseudo-elements (`::backdrop`,
  `::details-content`) animate only under `prefers-reduced-motion: no-preference`, and script
  animations, that glide and the theme crossfade included, check it themselves.
- **Cheap selectors.** Every hover change and transition frame restyles elements, so never pair
  `:has()` with a universal selector such as `.app-shell:has(…) *`: Chromium would search the
  whole app again on each recalculation. Mark app-wide states, such as the resize cursor while a
  divider is dragged, with a class on the root element.

## Tokens

| Group        | Tokens                                                                                                                           | Use                                                         |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Surfaces     | `--bg`, `--bg-sidebar`, `--surface-1…3`, `--surface-overlay`, `--surface-sunken`                                                 | Canvas, cards, raised controls, popovers and dialogs, wells |
| State layers | `--hover`, `--active`, `--selected`, `--input-bg`                                                                                | Translucent overlays that work on any surface               |
| Lines        | `--border`, `--border-strong`, `--border-hover`                                                                                  | Dividers, control outlines, hover outlines                  |
| Text         | `--text`, `--text-prose`, `--text-secondary`, `--text-muted`, `--text-quiet`, `--text-faint`                                     | Headings, chat prose, body, metadata, chats at work, placeholders |
| Accent       | `--accent`, `--accent-hover`, `--accent-fg`, `--accent-text`, `--accent-soft`, `--accent-border`, `--focus-ring`, `--focus-glow` | Primary buttons, links, selection, focus                    |
| Find         | `--find-match`, `--find-current`                                                                                                 | What Ctrl+F finds in a chat, and the match its reader is at |
| Status       | `--success`, `--warning`, `--danger`, `--info` with `-soft`/`-border` variants, `--danger-solid`                                 | Meaningful states and destructive actions                   |
| Usage        | `--pace-*`, `--meter-*`, `--quota-guide`, `--quota-guide-over`, `--quota-excess`                                                 | Limit bars and pace indicators                              |
| Accounts     | `--account-red`, `-orange`, `-yellow`, `-green`, `-teal`, `-blue`, `-violet`, `-pink`, `-brown`, `-gray`                         | The color that marks each account                           |
| Time report  | `--time-model`, `--time-reading`, `--time-work`, `--time-hold`, `--time-overhead`, `--time-unknown`                              | Who spent a reply’s time, in its report                     |
| Cost report  | `--chart-opus`, `-fable`, `-sonnet`, `-haiku`, `-mythos`, `-astra`, `-sol`, `-luna`, `-terra`, `-gpt`, `-rest`, `-one`           | Each model line in a chart, Other, and one series alone     |
| Comparison   | `--chart-less`, `--chart-even`, `--chart-more`                                                                                   | Less than normal, normal and more, in the Cost report       |
| Code         | `--code-*`, `--syntax-*`, `--diff-*`                                                                                             | Code blocks, highlighting and diffs                         |
| Type         | `--font-sans` (Geist), `--font-mono` (Geist Mono), `--font-brand`, `--text-2xs…3xl`, `--leading-*`, `--tracking-*`               | Interface text, and the marks that keep Geist               |
| Chat text    | `--chat-font`, `--chat-size`, `--leading-prose`, `--bubble-*`                                                                    | Messages, the composer, plans, documents, your bubbles      |
| Code text    | `--code-size`, `--code-ligatures`                                                                                                | Code blocks, diffs, commands and their output               |
| Shape        | `--radius-*`, `--control-*`, `--shadow-sm…xl`, `--backdrop`                                                                      | Corners, control heights, elevation                         |
| Widths       | `--chat-width`, `--page-width`                                                                                                   | How wide a chat's messages and a page get                   |
| Scales       | `--text-scale`, `--control-scale`, `--page-scale`, `--chat-scale`, `--code-scale`, `--radius-scale`                              | What lengths in pixels are multiplied by, usually 1         |

`--provider-color` is set per element from the provider catalog. Tint provider marks with
`color-mix(… var(--provider-color) 11%, transparent)` and draw the glyph with
`color-mix(in srgb, var(--provider-color) var(--provider-ink-mix), var(--text))`, which keeps the
mark legible in light themes.

Model marks are tinted the same way. `modelMark` in `src/lib/model-marks.ts` names a model's
line and version and sets `--provider-color` to the line's token, which is the same in every theme:
`--model-opus`, `--model-sonnet`, `--model-fable`, `--model-haiku`, `--model-mythos`,
`--model-astra`, `--model-sol`, `--model-luna`, `--model-terra`, `--model-flash`, `--model-pro`,
`--model-neon`, `--model-carbon`, `--model-hydrogen` and `--model-argon`.
GPT and Gemini models of no named line keep the provider color. `ModelMark.svelte` sets the line's
print beside its version in semibold tabular numerals, in three shapes: a pill in each Model picker
choice (one width for the usual versions, so the names line up), a tile on reply avatars with the
version beneath the print, and a chip on the Model trigger that draws the print alone, since the
selected name beside it already shows the version. The mark's edge is drawn over the print, so pale
prints keep their shape on light surfaces. A pill without a version keeps that width, with its
print at the start or, without a known line, the provider glyph in the middle.

Model line prints (`ModelIcon.svelte`) are the one exception to the Lucide outline rule: small
abstract compositions of flat shapes on a 64-unit canvas, like mid-century art prints, filling the
square they are given. Each line has its own palette in `theme.css`, `--art-<line>-0` for the
ground and `-1` to `-4` for its shapes, identical in every theme like the prints themselves.
Overlaps are drawn as paths of their own rather than clipped, so the prints use no ids and a page
can hold any number of copies: Opus arches under a pale sun, Sonnet three flowing ribbons, Fable two overlapping circles, Haiku a sun over a quiet horizon, Mythos a radiant sun disc, Astra a star cut by four quarter circles, Sol a striped setting sun, Luna a crescent in its halo, Terra layered hills, other GPT models quarter-circle tiles, Flash a zigzag split, Pro a faceted prism, Neon three lit tubes in their glow, Carbon a sheet of graphite's honeycomb running off the paper, Hydrogen a drop over still water, Argon four lobes of violet glow round a bright centre, and other Gemini models twin circles. Fable drew the four Gemini 4 lines (2026-12-09), with two more ideas for each in the verification record. A line without a `--chart-<line>` of its own (Flash, Pro, the Gemini 4 lines) takes Other's colour in the Cost report (`chartLines` in `src/lib/cost-report.ts`).

Account colors are a third identity palette. Each account has one of ten named colors
(`src/lib/account-colors.ts`), whose tokens have one value for dark themes and one for light ones:
bright on graphite, deeper on white. Unlike provider and model tints they fill their marks, so the hue reads
at a glance: `AccountMark.svelte` draws the agent's glyph in `--text-inverse` on the account's
color, as a 28px tile in an Agent picker choice, a 20px chip on the Agent trigger and a 52px tile
on a new chat's welcome. `.account-dot` is the same color as an 8px dot before an account's name
in running text, 10px beside a Connections heading. Set `--account-color` from
`accountColorValue`, never a raw color. In the Agent picker only accounts it names are filled: an
agent with one account on a computer keeps its tinted provider mark and the bot icon. Manage
account shows the palette as 22px swatches in one radio group, the chosen one ringed in its own
color.

A chat's row in the sidebar starts with both identities in one 18px mark (`ChatUses.svelte`), in
its gutter: the model's print, or the provider glyph on its tint, framed in the account's color
4/3px wide (two whole pixels where the display scales by 150%), with a 1px line of
`--bg-sidebar` between frame and print so a frame keeps its hue beside a print of the same color.
Every account is framed there, and a chat whose account is gone keeps its print unframed in the
same place, so the marks form one column under the folders' icons. The blue dot of a reply that
finished out of sight, or the red one of a reply that failed, ends the row.

A row stands as its chat does (requested 2026-12-27; `rowStands` in `src/lib/row-stand.ts`): grey, its
mark faded with it, while the chat works by itself, and in `--text` once it is your turn, on the
`-soft` color of what that is until you saw it: `--info` for a reply that finished, `--warning` for a
question, `--danger` for a failure. How grey is chosen in Settings → Appearance → Layout, up to
`--text-quiet`, the greyest that still reads on the sidebar at 4.5:1, and so are the faded marks and
the colors.

What the chat does or waits for is one icon at the row's end, before a running reply's plan count and
time (`rowIcon` in `src/lib/row-icon.ts`, requested 2026-12-16): in `--accent-strong` what is under
way, a compaction included, in `--warning` what holds the chat up, in `--text-muted` Agent
Studio's compaction of an idle chat and a landing turn held, and in `--text-faint` a snooze. Two are solid and share a place, the blue dot of a chat that finished
and the disc of one at its usage limit, whose slice is the share of its wait left
(`LimitMark.svelte`); the others are drawn in outline. A new state takes its place in that order
rather than a place beside the others, and reads in the row's hover as the rest do.

Charts take both identities. In the Cost report an account has its own color and a model its
line's, `--chart-<line>`: a value per theme near the line's print, chosen so that lines side by
side stay apart, also for color-blind readers. A color stays with its account or line whatever the
period or the filters show, in a paler shade for a second account of that color or another version
of the line. `--chart-rest` is everything folded into Other, and `--chart-one` a series alone,
whose hue also shades the heat map. Where amounts go both ways from normal, as the hours of a limit
per $100 do, columns stand above their baseline in `--chart-more`, an orange, and hang below it in
`--chart-less`, a blue, and the heat map fades both into `--chart-even`, a gray that an hour without
use never has. Neither hue is a status: more of a limit is not an error. Names and amounts stay in
the text tokens, beside a mark of the color.

## Themes, fonts and sizes

Settings → Appearance makes the interface the user's own, on each device for itself (requested
2026-12-06: "add full support for interface customization, be it theme (and colors), font, font
size, etc"): Dark, the default, Light or System, the theme each of them shows, every color of a
theme, the font and size of interface, chat and code text, line spacing, ligatures in code, how wide
a chat gets, how round corners are, on the desktop the window's zoom, how the sidebar's rows stand while
their chats work and once it is your turn, and whether its marks and messages move. A sample beside the controls, drawn with a chat's own styles, shows the look as it
changes.

`theme.css` holds the app's own look whole: Graphite, and Paper under
`:root[data-theme='light']`. What the user changed is written over it as inline custom properties
of the root element (`src/lib/appearance.svelte.ts`), and nothing else is but what the sidebar goes
by: the `sidebar-motion` class, there while its animations are on, and `data-at-work`,
`faded-icons` and `coloured-rows`, by which its rows stand. A device left alone
therefore shows `theme.css` as it is, and a token added there shows in every theme.

### Themes

A theme names an accent, a background and a text color, and may name seventeen more: the sidebar,
cards, lines, your messages, secondary and muted text, the four status colors, the code background
and six kinds of code (`src/lib/themes.ts`). `themeLook` turns them into tokens:

- The main three decide every neutral, in the proportions `theme.css` draws its own two looks, and
  everything the accent tints. A color the theme names wins over the one worked out for it. A new
  token that depends on them has to be worked out there too.
- Status and syntax colors, and those of charts in visuals, stay `theme.css`'s until the theme names
  its own or they would be hard to read. Account colors, model tints and prints, and the hues of the
  time and cost reports belong to no theme.
- Text keeps a contrast of 4.5:1 with what it stands on, and a color named for one kind of text
  3:1, so no choice can hide the controls that undo it. Where a color gives way, its picker says
  what shows instead.
- `data-theme` follows the background, not the choice of Dark or Light: a pale theme chosen for
  Dark is written over Paper, with the shadows and identity colors that suit it.

The built-in dark themes are Graphite, Black, Midnight, GitHub Dark, One Dark, Tokyo Night,
Catppuccin Mocha, Dracula, Nord, Rosé Pine, Gruvbox Dark, Everforest Dark and Solarized Dark; the
light ones are Paper, Sepia, GitHub Light, One Light, Catppuccin Latte, Rosé Pine Dawn, Gruvbox
Light, Everforest Light and Solarized Light. They never change: editing one makes a copy of the
user's own (Nord copy), which takes its place and is then edited, renamed, duplicated or deleted
itself, the theme it began as returning. A new background or text color lets go of the colors that
came with the built-in theme to suit the old one, and keeps those the user picked. Contrast moves
text, lines and surfaces away from the background or towards it. Copy as text gives a theme as JSON,
which Import theme takes on another device, also in the code fence a chat wrote it in.

### Fonts

Interface, chat and code text have a font each (`src/lib/fonts.ts`), chat text the interface's until
it gets its own. Beside Geist and Geist Mono the app brings Inter, Atkinson Hyperlegible,
OpenDyslexic, Source Serif, JetBrains Mono and Fira Code (`src/lib/fonts.css`), whose files a page
reads only once text uses them; the Viewer keeps Geist with its shell and the others once used
(`src/service-worker.ts`). The picker also offers System, System serif and the fonts installed on
this computer that have Latin letters (`installed_fonts`: DirectWrite, AppKit or fontconfig), for
code only those whose letters all have one width. A browser cannot list them, so there the page
measures which of the familiar families it has. Any other name can be typed, and one this device
lacks says so. A font other than Geist may lack the bold or italic a text asks for, which the engine
then draws from its regular one (`--font-synthesis`). Ligatures in code are offered once code has a
font of its own, since Geist Mono has none. The wordmark and the agents' glyphs are drawn marks and
keep Geist (`--font-brand`).

### Sizes

A size is that of normal text: 13px for the interface (11 to 20), 14px for chat (11 to 28) and
12.5px for code (9 to 24). Each becomes a scale, 1 at the usual size, which the rest follows:

- `--text-scale` scales `--text-2xs…3xl`. `--control-scale` grows at three fifths of its pace, since
  most of a control is room around its text, and scales `--control-*` and every icon (`.lucide` in
  `styles.css`, and the sidebar's drawn marks such as `GaugeMark`, which zoom by it too), so an icon
  is given its usual size.
- `--chat-scale` scales messages, the composer, plans and documents with the room between their
  paragraphs; `--code-scale` scales code blocks, diffs, commands and their output.
- A length that holds text is written in pixels times its scale, such as
  `calc(58px * var(--text-scale))`, a column or an indent that makes room for an icon times
  `--control-scale`, a page or a dialog times `--page-scale`, which smaller text leaves at 1, and the
  width of a container query in `em`, counted from the container's own text, so larger text folds a
  row as a narrower window does. Code that works out pixels reads `textScale`, `controlScale` and
  `chatScale` from `appearance`. Media queries, avatars, the sidebar's model marks and the widths at
  which side panels dock keep their pixels.
- With interface text of 15px or more the chat's toolbar (`larger-text`) folds its actions into … in
  a wider chat, and wraps its settings onto another line rather than cut their names short.
- An icon beside the first line of text that wraps is put where its middle meets the line's, since
  the line grows faster: `calc(9.5px * var(--text-scale) - 7.5px * var(--control-scale))` down for a
  15px icon whose line's middle is 9.5px down. Its own zoom multiplies a margin of the icon itself,
  which is therefore divided by `--control-scale`.
- `.unscaled` keeps the app's own sizes for what it holds. The workflow graph uses it, since its
  cards stay where they were put, and takes the interface's size as its usual zoom.
- On phones a field's text stays at 16px or more, since iOS zooms in on a smaller one.

Zoom is the desktop window's own, in a browser's steps from 50% to 300%: Ctrl (Cmd on a Mac) with
`+`, `-` and `0`, or Settings. The Viewer leaves it to its browser.

### Where the look is kept

This device's settings hold it, never the workspace, exports or sync (`src/lib/device-storage.ts`:
app data on the desktop, local storage in a browser): `agent-studio.theme` is `dark`,
`light` or `system`, and `agent-studio.appearance` holds only what differs from the app's own look,
each value read by itself, so one this release cannot read is the app's own again. Nothing shows in
another theme first: a script in `app.html` paints the background before the app has loaded, from
`agent-studio.opening-looks`, and the desktop window opens in the background and at the zoom its page
last had, which it keeps in app data `window-look.json` (`set_window_look`,
`src-tauri/src/appearance.rs`). A window built again after WebView2 failed and claude.ai panes take
both too. WebView2 fills a dark window with `#121212` until its page's first frame, whatever color it
is given, so it starts clear, with the window showing through, and gets the background once the page
reports that frame.

On Windows and macOS the window is dark or light as the app is, for the system's menus in it and for
the pages in its frames. `prefers-color-scheme` therefore tells the app's theme there, and the
system's only under System.

### Frames

Visuals and screens reach nothing of the app, so the theme's colors, the fonts, with the files of
bundled ones as data, and the corners are written into their pages (`src/lib/frame-look.ts`); the
app's own look writes nothing, since the pages hold it. A visual belongs to the chat's text and takes
its font, size and line spacing, while a screen is a page of the interface. The size is the scale of
the whole frame, so whatever a page sizes itself grows along. An open screen takes a new look without
loading again, and a visual is drawn again. A page made with the kit gets its parts, its drawings and the
values both draw with as well (`src/lib/kit.ts`; The kit in docs/SCREENS.md). Artifact pages keep the look they were written with, dark
or light with the window if they follow `prefers-color-scheme`.

## Brand

The Agent A mark is an A-frame in the text color with a lime head (the agent) and crossbar, drawn
on a 64-unit grid in `BrandMark.svelte`. App icons place it on a graphite tile with a soft lime
glow. Icons at 16–32px use a heavier variant, and 16px drops the crossbar so the figure stays
legible. `node scripts/brand-icons.mjs` regenerates `static/agent-studio.svg`,
`static/favicon.svg`, the web and PWA PNGs, and the Tauri icon set from that geometry; change the
mark in the script and `BrandMark.svelte` together.

## Primitives

- **Buttons:** `.primary` (accent fill), `.secondary` (raised neutral), `.danger` (solid red for
  confirmed destruction), `.text-button` (inline action), `.icon-button` (32px ghost).
- **Icons:** Lucide outlines at their default stroke; never fill a glyph for emphasis (model line
  prints are the one exception, see above). Give one its usual size: it grows with the controls
  around it. Choose one that stays clear as an outline: Stop response uses `CircleStop`, because an
  outlined square reads as an unchecked checkbox.
- **Fields:** text inputs, textareas and `ChoicePicker` in its `field` variant share one outline,
  hover and focus treatment. Checkboxes use `.checkbox`.
- **Dropdowns:** always `ChoicePicker.svelte`; the triggers in a chat's toolbar and composer are
  borderless pills with an icon.
  Choices with icons of their own draw them through `optionIcon` at 16px, muted until the choice
  is highlighted or selected, as the Folder list does. A list that can be long, such as Branch's or
  a font's, is `searchable`: a field in its heading's place, focused as it opens, filters it by name.
  Choices of several kinds stand under a muted heading for each (`group`), which a filter leaves them
  under, as the Sub-chats of a chat's toolbar do.
  What the field holds can be a choice of its own (`typed`), and each choice can be drawn in a font
  of its own (`optionFont`).
  An `iconOnly` trigger is its icon alone in a square, its choice named by `title` and kept in a
  clipped name for assistive technology; `accent` dresses it as a toggle that is on; and
  `footer` puts controls below the list, such as Branch's Worktree checkbox, which Tab reaches
  from the list's field, Shift+Tab leaving them for it and Tab from the last going on past the
  trigger.
  A popover begins where its trigger begins; with `alignEnd` it ends where the trigger ends, for
  one at the end of its row whose width changes while the popover is open, such as Reasoning's.
  The toolbar caps each picker, which its trigger fills, at 220px and the Agent's at 280px (170px
  and 220px in windows up to 1100px wide), and the composer its two at 220px, times the text's
  scale: a cap on the trigger alone leaves the room a longer name asked for empty beside it.
- **Composer row:** the tools (Build/Plan, Fast, Compare, Attach images, Templates and, for a new
  chat, Branch), then the next message's Model and Reasoning beside the send button (requested
  2026-12-07: "move the model and reasoning to sit next to the send button"). Every tool but
  Build/Plan is its icon alone (requested 2026-12-06: "make all buttons apart from the Build/Plan be
  icon only (remove label from fast and templates) for consistency"): a `--control-md` square,
  named on hover. Toggles share Fast's look: quiet
  while off, the accent while on, as Branch is while Worktree is on or another branch than the
  folder's is chosen. The tools are items of the row itself (`display: contents`), so the row wraps
  them like words and what follows them keeps to the end of the last line while it has room. Model,
  Reasoning and the send button never part (`.composer-send`): the longer name gives way first. Where
  the chat runs and who answers stay in the toolbar above.
- **Composer row on phones:** one line for everything (requested 2026-12-08: "make the "build" a icon
  only and if possible fit everything into one line (can make the reasoning and model icon only or
  smaller in some way)"). What loses its word still tells what it holds: Build/Plan is its icon, in
  the accent while Plan is on, as a toggle; Model is its mark with the version (`ModelMark`'s
  `badge`), as high as Steer and with its corners (requested that day: "For consistency, can you make
  the model picker be the same height as the steer one?"); Reasoning is its icon over one 3px mark for
  each level, lit up to the one chosen, and none for Default (`ReasoningLevel.svelte`), which hang
  below it so that the icons stay in line, or the ∞ of Persistent alone, on wider windows too. The
  tools
  share what the send button's side leaves, all 44px high and equally wide, 44px at most. Their
  `flex-basis` is the 27px they can give way to, which is what makes the row wrap, so a very small
  phone gets a second line instead of smaller targets. Check it with a new chat's six tools and with a
  running reply's Steer, at 360px and at the largest text.
- **Stop and Steer:** the send button also stops a running reply (requested 2026-12-07: "Move the
  stop button to the send button itself, and rename the steer now to just steer with an icon, you
  can show the icon only when there is no space"). It is Stop response, in `--surface-2` with an
  outline, while there is nothing to send, a spinner while the reply is stopping, and the accent's
  arrow once something is written or attached. Steer comes before Model and Reasoning, at the end of
  the tools' line while that has room for its icon (`.composer-steer`), so the three stay in place
  as a reply starts or ends. It shows its word too where that line holds both, and is a square with
  its icon elsewhere: CSS alone chooses, from the line's room and the word's width, which the page
  measures since fonts differ, so the word is never cut. On phones it stays `--control-md` high
  inside a 44px touch area.
- **Composer at rest:** in an open chat on a phone the composer is one line until it is used
  (`.composer-area.at-rest`, [MOBILE.md](MOBILE.md)). The field is that whole line, 54px high out to
  the composer's border, for a finger to find; the 44px send button keeps 5px from the border above,
  below and beside it; and a draft longer than the line fades out before the button. What stays in
  view keeps its place as the composer opens: the start of the text, and the usage bars, whose labels
  come above them.
- **Few choices:** two to four short ones worth seeing at once, such as Corners, are a
  `SegmentedChoice.svelte`: a radio group on `--hover`, like a list's filter.
- **Numbers:** `NumberStepper.svelte` steps a number with its buttons and the arrow keys, and takes a
  typed one on Enter or when the field is left. `ValueSlider.svelte` sets a value along a line.
- **Colors:** `ColorPicker.svelte` shows a color as a swatch beside its name and opens an area of
  saturation and brightness, a slider of hues and the color as text, with suggestions and, in a
  browser that offers it, a color taken from the screen (WebView2 calls each one off).
- **Sliders:** for ordered choices, such as Reasoning, a `ChoicePicker` with `slider` opens
  `ChoiceSlider.svelte` instead of a list: a 6px `--border-strong` track with a 10px
  `--text-faint` dot at each stop, filled in `--accent-strong` up to a 20px `--accent-strong`
  thumb ringed in `--surface-overlay` (the dots it passes turn `--accent-strong`, a
  `--focus-glow` halo shows while it is dragged and the focus ring from the keyboard), and each
  stop's name under it at `--text-xs` in `--text-muted`, the chosen one in `--text`. The thumb and
  fill glide over `--duration-slow` with `--ease-out`, through transforms only, and follow a drag
  at once. The popover widens with the stops and the text (`sliderWidth`), and names that would
  still touch, as larger text makes them on a phone, take turns on as many lines as they need. An
  option `apart` lies past the scale's end and does more than one more step of it would, as
  Persistent does: a drag that overshoots, and the End key, stay at the option before it, and one
  has to rest on it for half a second, while its name lights up. A press or an arrow key chooses it
  as any other.
- **Tabs:** a switch between whole sections, such as the sidebar's Agent and Workflow modes or
  Model context's categories, is text tabs over a hairline with a 2px `--accent-strong` line
  under the chosen one; a filter of one list, such as Active, History and Screens, is a segmented
  control on `--hover` with `--radius-md` corners. Neither is a pill.
- **Empty lists:** a sidebar list with nothing to show centres a 36px `--surface-1` tile with a
  muted icon of what it lists above one short line in `--text-secondary`, such as No workflows or,
  while searching, No matches (`SidebarEmpty.svelte`); a list still loading keeps a plain line.
- **Selected rows:** the open chat or draft in the sidebar has the selected background and an
  accent bar at its left edge.
- **Day divisions:** where a chat continues on another day, the day's name in `--text-muted` at
  `--text-xs` sits in the middle of a `--border` hairline that spans the conversation
  (`.message-day`), with more room above it than below, so it reads as the start of that day's
  messages.
- **Compactions:** a `/compact` reply, the user's or Agent Studio's while the chat was idle, is one
  row in the reply column in place of a reply of its own (`CompactionRow.svelte`, requested
  2026-12-20: "too much information and a complete separated area"): a `FoldVertical` icon, how it
  went and the context it compacted with what that left (Compacted while idle · 708K → 70K tokens)
  in `--text-muted` at `--text-xs`, then a `--border` hairline on to the conversation's edge, since
  what came before is a summary now. While the user's runs it reads in `--accent-text` beside the
  spinner with its time; a failed one reads in `--danger` with Retry. Exact counts, the reason and
  how long it took are its hover.
- **Live state:** a running reply shows the accent spinner (`Spinner.svelte`), like running calls and
  plan steps, beside Responding in its heading, or Compacting context while it compacts its context.
  Agent Studio's compaction of an idle chat alone stays in `--text-muted`, its row's time included,
  since no reply is at work then (requested 2026-12-20: "make the "live" compact back to green, only
  the auto idle compaction should be gray"). Its sidebar
  row ends with its elapsed time instead, in `--accent-text` and the compact form running calls use (12s,
  1m 12s, 1h 7m), counted from the shared clock in `src/lib/clock.ts` that the reply footer's
  elapsed time also reads; a reply whose start cannot be read keeps the spinner there. A reply
  working through a plan counts its steps just before that time in `--text-muted`, a step from its
  start (2/3 while the second runs, 5/5 on the last), as the footer's Plan toggle counts them; the
  row's other marks, such as the hourglass of a chat that waits, come before the count, so count and
  time stay together at the row's end. What a chat has under way on the computer has a mark in the
  accent, and one for each when it has several (`WorkMark`): a hammer that strikes while it builds, a
  flask that bubbles while it runs tests, a gamepad that rocks while it runs a game or an editor and
  a train that rolls while its branch lands on a merge train. Its running reply shows the same marks,
  still, in a quiet card (`PcActiveCard`: `--surface-1`, a hairline border, facts on one wrapping
  line), where a wait's card is full and in the warning colour (`PcHoldCard`), and so do the
  Reservations window's entries. After the reply ends, a chat whose Monitor watches
  still run ends its row with the accent `Activity` trace that Work history gives Monitor calls,
  a pulse running along it (`MonitorMark`), until they report their outcome and its agent is done
  with it; the unread dot comes after that, at once only for a reply that failed. A reply compacting its context adds `CompactingMark` to its row while the compaction
  runs: two chevrons pressing a line flat, in `--accent-strong`, or `--text-muted` for an idle
  chat's. A message another chat sent that the
  chat's agent has not read yet (`chat_message`) waits in an accent `Mail` envelope after the
  row's title: a hairline wire led by a glowing point, one stroke with rounded corners, is drawn
  from its sender's mark along a rail 6px left of the rows, clear of the open chat's bar, which an
  end at that row meets without crossing, into its reader's mark, where the envelope then shows;
  windows holding its parts slide open over it, so only transforms move, and the envelope lifts
  away, opened, once its agent reads
  it. While a reply waits for your answer to a
  question or form, it asks for attention in orange (`--warning`): its row and heading show
  `MessageCircleQuestionMark` instead, the row's tilting now and then, the heading reads Waiting for you, and the waiting
  question, plan approval or MCP form card has an orange border. Choices inside the card and its
  primary action keep the accent.
- **Resource meters:** CPU, memory and GPU are three 4px level meters 16px high among the sidebar
  footer's buttons (`ResourceTracker.svelte`; bars stacked there read as a menu), each the whole
  computer's use in `--chart-rest` on `--meter-track` with Agent Studio's part over it in
  `--accent-strong`, filling upwards through transforms alone. Settings → Appearance may give them a
  row of their own above the buttons, as bars filling from the left with their names and values, or
  leave a `Cpu` button alone. The details' charts stack the same two colors, Agent Studio's under the
  rest ([RESOURCES.md](RESOURCES.md)).
- **Overlays:** `.modal` and `ConnectionDialog` for dialogs, `--surface-overlay` with
  `--shadow-lg`/`--shadow-xl` for popovers and menus.
- **Modal dialogs** are drawn beside what opens them, at the page's level, never inside a row, a
  disclosure or anything else the page can move or hide: a hidden one still holds the whole window
  inert, with nothing to close (docs/DIAGNOSTICS.md, 2026-12-18). Open a panel docked beside the
  chat through `showPanel`, which leaves Escape to the dialog over it.
- **Disclosures:** quiet rows with a leading icon, a rotating chevron and a hover layer; expanded
  groups indent their children behind a hairline. Closed `<details>` content is `display: none`
  rather than Chromium's `content-visibility: hidden`, which a text selection across it restyles
  all at once. Chat disclosures render their contents on first expansion (`revealedDisclosures`
  in `src/lib/disclosures.ts`) and keep them afterwards. A `<details>` takes its state through
  `bind:open`, never an `open={…}` attribute, which Svelte writes again with whatever else of the
  element changes, over what the reader did.
- **Frame:** in a window wider than 760px, as in Linear, the sidebar lies on the window's own
  surface (`--bg-sidebar`, without an edge of its own), and so do the window's title and its
  buttons. Below them what is shown is a card: `--bg` inside a `--border` line with `--radius-xl`
  corners and `--shadow-md`, 12px from the window's sides and bottom; a chat (`.card-layout`) and
  a side panel docked beside it are two such cards, the gap between them the handle that resizes
  the panel, and Settings, Connections and the Cost report are one (`.page-card`). The window's
  title names a page once: they keep their `h1` for assistive technology alone (`.page-name`).
  Phones keep the page edge to edge.
- **Cards:** `--surface-1`, `--border`, `--radius-xl`. Settings sections and provider groups use
  them; inside the frame, avoid nesting more than one card level.
- **Code blocks:** `--code-bg` with a hairline border. Copy and Run are small text controls with
  a 13px icon that fill the block's top right corner in the block's own surface, so a long first
  line ends cleanly under them. They appear on hover or focus and are always shown, in a row above
  the code, on touch screens and phones. A control reports what its click did in place (Copied in
  `--success`, Opening… with the spinner, Not copied in `--danger`) and returns to rest.
