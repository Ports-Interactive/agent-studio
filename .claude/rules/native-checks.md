---
paths:
  - "native/pictures/**"
  - "native/vendor/**"
  - "native/{FORK.md,gpui-fork.json,Cargo.toml,build.rs}"
  - "native/src/{testing,pictures,drawn_tests}.rs"
  - "scripts/{gpui-fork,native-*,hidden-desktop,mac-desktop}.mjs"
  - "scripts/{hidden-desktop.ps1,mac-desktop.m}"
  - "src/lib/native-*.test.ts"
---

# Checking the native window, and its GPUI fork

- `native/README.md`, Checks, has the commands, and `scripts/release/checks.sh` all of them as parts. Before a push that changes `native/`: formatting, Clippy in its three ways (`--all-targets --features pictures,checks`, `--bins --features speed`, and `native-macos-check.mjs` for what only a Mac builds), `cargo test --lib -- --skip rules::`, the owner's rules at the places the change touches (`RULES_AT=<place> cargo test --lib rules::`; the whole of them is for a release), the pictures of what it can affect, and the checks in real windows that cover it.
- **Real windows open on a desktop nobody sees** (`scripts/hidden-desktop.mjs`), never on the owner's screen, and nothing copies the screen for a picture. Begin no move and no menu of the system's there (`SC_MOVE`, `TrackPopupMenu`): they hold the mouse, and it is the owner's, whose pointer jumped and whose clicks went to the hidden window. `Loop` in `whole.rs` stands in for them. No build with an identity of its own alerts or chimes, unless alerts are what is checked (`notifications.md`).
- **Every build is called `agent-studio.exe`,** as the owner's running app is: end only a process you started, by its id and path.
- An app these checks start asks Windows for the elevation that sharing Claude's and Codex's files takes, which a hidden desktop cannot show: Windows then puts a box over the middle of the window, which takes clicks and the wheel there until its OK is pressed.
- **See a test fail before you write what it is for,** since several had turned out to pass for nothing. Never take a change out again afterwards to see it, by hand or by a switch: that alone took 8 of the 22 hours of one request (the owner, 31 December 2026).
- **Judge speed by the work of each frame** (`native-speed.mjs wheel-busy wheel=<how a chat's id begins> wheel-heard`), since by the clock one and the same chat varied tenfold, and smoothness by what the display showed (`display` there): the time between our own frames hid that a fifth of its frames had nothing new. It says for how many of them the compositor was late itself: every window stands still at those.
- **`native/vendor` is the GPUI fork's last commit and nothing else** (`native/FORK.md`). A change is a commit of the fork's own history, made with `node scripts/gpui-fork.mjs commit`, and a correction is folded into the commit it corrects, so that a new GPUI stays a rebase. A change to it runs GPUI's own suite over it, without `test_clipboard`, which writes to the owner's clipboard. Nothing goes to GPUI's repository from here: they want a person to open a discussion first.
