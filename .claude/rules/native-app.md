---
paths:
  - "native/**"
---

# The native window

2.0's desktop window is drawn in Rust with GPUI, over the core 1.x uses. `native/README.md` says what is where and how to check it, `native/SCREENS.md` how a screen is made, `docs/standards/native-window.md` how a part is drawn and proved.

- **A rewrite is welcome, a worse app is not.** What 1.x does 2.0 does too, unless the owner dropped it. While 1.x is released, a change to what both do goes into both. Take nothing from the branch `2.0-codex`, an experiment.
- **Its own toolchain.** `native/rust-toolchain.toml` names it. Never change the computer's default, which `src-tauri` builds with.
- **A screen owns nothing.** What the window does goes through the interface API (`native/src/client.rs`). A screen reads `cx.model()` and asks it for changes, copies nothing the model holds, and calls another area rather than draw anything of its. Lists read chats without their work and without their artifacts' pages: nothing reads a whole chat for a row.
- **The window's thread never waits.** File, process and network work goes to the core's runtime and `panics::spawn_blocking`; WebView2 and Explorer's taskbar have a thread each.
- **Drawn as its design.** Elements of `crate::kit`, laid out by the design's own stylesheets (`native/look`), the only place of colors, sizes and spaces; `cx.look()` has the same tokens for what is no element. What the picture check finds off by a pixel is a rule of Chromium's not found yet: never round or nudge it by hand.
- **Presses.** What lies over content that scrolls and only stops presses is `.block_mouse_except_scroll()`: `.occlude()` eats the wheel as well. A control in a bar that drags the window does `.occlude()`, or the system takes a press on it for the bar's. The bar then gets none of its presses, so it answers the other button as the head does, and where the wheel has to pass it, `kit::across` lies over it. No test in a simulated window presses as the system does, so a click passes there though the real one moves the window: ask `Window::hovered_window_control`, as `shell_tests/buttons.rs` does of every control, and run `node scripts/native-web-smoke.mjs whole`.
- **Names are long.** Agents name plan steps, commands and chats by whole sentences, which no sample does. In a line of several things the long one gives way, and a time, a number, a label or a word such as Ran or failed never does. Nothing sees to that by itself: say it for each new line in `window.css`, and add the line to `shell_tests/names.rs`.
- **A frame draws what changed and nothing else,** and a window nobody sees draws nothing. A kept part (`kit::kept`) is drawn again as an entity it read is notified or the number it is given changes, so state in a `Cell`, or changed without `notify`, stays out of sight: put it in the number, notify, or refresh the window. What is drawn often is named in `drawn_tests.rs`.
- **Scrolling keeps the display's pace while other chats work,** each of which tells something many times a second. A frame of the wheel draws nothing that was in sight before. What any chat may change is compared by what it shows before it is drawn again (`kit::tells_shown`, `kit::apart`), and what goes over all chats asks `Workspace::all()`, never a hash table for each.
- **Motion that lasts** goes through the fork's scene animations by the app's one clock (`animation_epoch`), never through `request_animation_frame` or a timer that notifies: marks of one kind beat together, and none starts anew as it is drawn again.
- **The first frame that shows a place is what it comes to.** Know what it goes by before it is drawn; until its first answers are there the place before stands, a quarter of a second at most (`shell/shown.rs`). News may move it later, its own drawing may not. A new place goes into `shell_tests/swaps.rs`.
- **What comes with a new control or state:** its place in the pictures beside the design, a test that reads it aloud, and, where it shows text to choose from, what Find reads (`Piece::says`).
- **The core is built here with other features than in 1.x.** GPUI's crates make `serde_json` keep an object's keys as they come, for which 2.0.0 refused every chat of 1.x. After a change to the core run its tests that way too (`native/README.md`, Checks).
