---
paths:
  - "src/routes/**"
  - "src/app.html"
  - "src/lib/components/**"
  - "src/lib/*.{css,html}"
  - "src/lib/{appearance.svelte,appearance-settings,themes,fonts,colors,anchorPopover,drawerSwipe}.ts"
  - "docs/standards/design-system.md"
---

# The Svelte page: 1.x's window and the phone

docs/standards/design-system.md has how to choose a color, a length and a control, docs/standards/performance.md what was slow and how to measure. `src/` is 1.x's window on `development`, and the phone's page alone on `2.0`.

**`+page.svelte` holds parts of many areas,** whose rules do not load for it: before you change one there read its rule (`chat-view.md`, `composer.md`, `toolbar-and-models.md`, `sends.md`, `sidebar.md` and `sidebar-states.md`, `sync.md`, `workflows.md`).

**How it is drawn.**

- Tokens only. They live in `theme.css`, shared parts in `styles.css`. No raw color, no uppercase micro-label, and no native `select`: `ChoicePicker`, with `field` in forms.
- **Each device may change theme, fonts, sizes and corners,** and only what differs is written over `theme.css`. So sizes are tokens or pixels times their scale (`--text-scale`, `--chat-scale`, `--code-scale`), heights `--control-*`, corners `--radius-*`, and container queries go by `em`. A token that depends on background, text or accent is worked out in `themeLook` too. A built-in theme never changes.
- **A page of an older release may be open beside this one,** and leaves out what it does not know as it saves. A new theme, color or way of the rows goes into `settingsThere` (`appearance-settings.ts`), by which it comes back.
- A new chat shows no suggestions and no line on the CLI's login: both were there and were taken out.
- As few words as can be: headings, labels, values, states, errors, warnings, one line where something is missing. No introduction, description or tip, and no hover text that says the label again. The same holds for text the host writes.
- The composer's tools are icons alone but for Build/Plan, Model and Reasoning, which show what they hold (the owner's words). On a phone all stand in one line.

**How it moves.**

- Only opacity and transforms, presses by `scale`. What appears fades, so that nothing measured moves. Nothing loops but what is live.
- A loop turns an HTML box around an icon, never an `svg` or a part of one: browsers move that on the window's own thread at every frame. Animations of pseudo-elements other than `::before` and `::after` stand under `prefers-reduced-motion: no-preference`, which the global rule does not reach.
- Never `:has()` with a universal selector, as `.app-shell:has(…) *`: it searches the whole app at each change of style. Mark such a state with a class on the root.

**What it may cost.**

- Nothing copies the whole workspace: `performance-guards.test.ts` fails on it, and on what else once froze the window. An exception goes into its list with its reason.
- Accounts come from `runtime.fleet()`, a chat from its own file. Relay polls and timers must not start an effect's work again.

**What it does.** Components know nothing of the desktop: they ask through `transport.ts`. The desktop opens in the chat. A browser opens on sign-in, and shows and mounts nothing else before the server confirmed the session. Every icon of the app is made by `node scripts/brand-icons.mjs`.
