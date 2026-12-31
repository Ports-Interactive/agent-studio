# Browser tests

How the tests in `tests/` are run and written, and what makes one pass or fail for nothing. [development.md](development.md) says which ones a change
needs.

## Running them

- Take a port of your own: `STUDIO_TEST_PORT=1467 npx playwright test <specs>`. On port 1420 Playwright takes whatever server answers there, which may
  be another checkout's, and then tests that checkout's code.
- One run in a checkout at a time: each clears `test-results`, and the first then fails with ENOENT.
- Start the dev server after `npm run build`, never before, and don't edit `src/` while a run uses it: Vite reloads the pages.
- A new checkout's first run meets libraries Vite has yet to prepare and reloads every open page once. Open the app first and load what it loads on
  demand: `node scripts/warm-dev.mjs . <port>`.
- On a full computer run them over the built page: `npm run build`, `npm run preview -- --host 127.0.0.1 --port <port>`, with three workers and
  `--shard` for parts side by side, each with an `--output` of its own. Specs that load a module of `src/` in the page need the dev server:
  `model-viewer`, `model-texture`, `appearance` and `chat-answer`.
- Stopping the shell of a run leaves its runner, its browsers and its server. Find them by your port, check that they are yours, and end that tree.
- A command such as `npx playwright test > log; echo "exit $?"` ends with 0 whatever failed: read the code it wrote.

## One that fails

Find out why. A test that fails now and then has a cause as any other, in the test or in the app, and [plan.md](../plan.md) lists those nobody has
found yet. What helps to tell:

- **A blank page** lost a request on its way. Its trace says so (`*.network`, `_failureText`): `ERR_NO_BUFFER_SPACE`, `ERR_NETWORK_CHANGED` as WSL
  starts, `ERR_ADDRESS_IN_USE`.
- **Several at the same second** are a reload of Vite: look for "optimized dependencies changed" or "will cause the page to reload" in its output.
- **The change or the load?** Run both versions at the same moment: a second worktree of the base with a server of its own, the test in turns on both.
- **Every run on unchanged code** is a fault of the app.

## Writing them

- **Look that something is there before you measure it.** An event of the mock in a wrong shape is dropped without a word (a `reasoning` without
  `truncated: false`), and a check of nothing passes.
- **A `text` event holds the whole answer so far** and takes the place of the one before. A shorter one makes the reply shrink, and the chat holds
  blank room instead of following.
- **Read two places in one `evaluate`,** never by two `boundingBox()` calls: the chat glides for up to 700 ms after a message.
- **Nothing wider than its box:** compare `scrollWidth` with `clientWidth` as well as the boxes, and use a long name without hyphens, since those
  wrap.
- Wheel over `.chat-scroll` after a `hover()` there, or the sidebar scrolls.
- `pairedDesktop(page)` in `tests/chat-follow.spec.ts` is a small desktop beside a real relay.
- Never run `npm run check` or `npm run build` while a dev server serves a run: the check begins with `svelte-kit sync`, which writes files that Vite
  watches, and every open page reloads.
- Whether the page can be installed shows only in a profile that stays (`launchPersistentContext`): in Playwright's usual one Chromium says
  `in-incognito` of a good page too.
- See a test fail before you write what it is for. Never take that out again afterwards to see it.

## WebKit

The macOS and Linux apps and the phone run it, and Playwright's differs from Edge and from the real ones:

- A drag that starts where nothing can be selected still selects the text it goes over. A press inside a selection starts the browser's own drag,
  after which no `pointerup` comes, and the next press comes as `mousedown` alone. A view that is moved by dragging takes `preventNativeDrag`, and a
  press is either event.
- A button that is clicked takes no focus, so a dialog opened that way gives it back to the page. Open it from the keyboard in a test about focus.
- `tap()` sends no `click` for an element whose `pointerdown` was prevented, where an iPhone does: use `click()` there.
- `emulateMedia({ reducedMotion })` takes hold with the next frame.
- Playwright's honours an unprefixed `user-select`, which Safari does only from 27.3.

## What moves

- **Frame by frame:** pause every animation that ends and set its time:
  `for (const a of document.getAnimations()) { if (a.effect?.getTiming().iterations === Infinity) continue; a.pause(); a.currentTime = ms; }`. Picture
  `.chat-scroll`, not the part itself: a row that leaves can stand outside its box. `::details-content` is missing from that list: read its opacity.
- **As a film:** `recordVideo` of a browser context, 25 frames a second.
- **On the compositor or not:** trace `devtools.timeline` and `blink.animations`, and look for `compositeFailed` at the events named `Animation`. Only
  opacity, transforms and `scale` stay off the window's thread.
