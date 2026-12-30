# The window of 2.0 is drawn in Rust, and the phone stays a page

Holds since December 2026.

**What was decided.** 2.0 draws its desktop window with GPUI, in Rust, over the core 1.x stands on. The Viewer on the phone stays the Svelte page it
is, and the relay stays as it was. Web content stays web: artifacts, screens, visuals, claude.ai pages, 3D models, video and sound show in web views
beneath the window's own drawing, so that menus cover them and the chat clips them: WebView2's on Windows, WebKit's on a Mac since 29
December 2026, and none yet on Linux ([plan.md](../plan.md)).

**Why.** The window was a page in WebView2, and everything it did went through one thread that has 4 ms for a frame on the owner's display. The
owner's rule for the change: a rewrite is welcome, a worse app is not. So each part was drawn beside 1.x's own and compared until it looked, moved and
behaved at least as well, before 2.0 went out.

**What else was looked at.**

- *A first window in Rust,* on the branch `2.0-codex`, by another agent. It is kept as it was, and nothing is taken from it.
- *One native app for the phone too.* GPUI's build for the web draws a single canvas, which its own makers call fit for showcases only.
- *Moving the work and the drawing at once.* The work moved first, inside 1.x and one part at a time ([one-core.md](one-core.md)): what goes wrong
  there goes wrong small, and the owner's app has it long before the new window.

**What follows.**

- **GPUI is changed where it lacks something,** in a fork that is a history of its own ([native/FORK.md](../../native/FORK.md)). GPUI is not finished
  and changes between releases, so each change stays small and separate, and a new GPUI is a rebase.
- **Layout and letters follow Chromium's rules,** since a design is made and judged in a browser. GPUI's text had come out wider because it left out
  the kerning of the fonts.
- **Each live web view costs memory** and the graphics card's time, so few are alive and the others show their last picture.
- **`2.0` merges `development` at least once a week,** as long as both are released, or the two drift apart.
- **What nobody can do alike:** emoji have flat colors, since GPUI draws no gradients of a font's.
