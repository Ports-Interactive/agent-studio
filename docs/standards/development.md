# Working on the code

How to set up a checkout, what to run before a push, and what to do with somebody else's pull request. `CLAUDE.md` has the commands of every day,
[browser-tests.md](browser-tests.md) how the browser suite is run and written, [real-app.md](real-app.md) how a real build is tried, and
[releases.md](releases.md) how a version goes out.

## What it takes

- Node 24 or newer, since the scripts are TypeScript that Node runs as it is. Then `npm ci`.
- Rust's stable toolchain for `src-tauri`. For `native` rustup fetches the one that `native/rust-toolchain.toml` names, and only if `cargo` runs in
  that folder.
- What Tauri asks for on each system. On Windows that is Microsoft's C++ build tools and WebView2.
- Edge for the browser tests, and once `npx playwright install webkit` for those that also run as the phone does.

A development build has the identity of the installed app, so it hands over to that one and ends while it runs, also from the tray. Give it another
one ([real-app.md](real-app.md)).

## What is built of what

| | What it is |
| --- | --- |
| `src-tauri/core` | What the app does. It builds and runs its tests without Tauri, and knows no window |
| `src-tauri/src` | The window of 1.x, in Tauri. It hands the page's calls to the core and keeps for itself only what a window alone has: the tray, the taskbar, its own health, claude.ai's pages, the app's updates |
| `src-tauri/server` | The core alone, as a server runs it |
| `native`, only on the branch `2.0` | The window of 2.0, over the same core. A workspace of its own, on a newer compiler: [native/README.md](../../native/README.md) |

- Cargo's build, Clippy and tests in `src-tauri` cover its three crates. `cargo fmt --manifest-path src-tauri/Cargo.toml` alone formats only the
  window's: it takes `--all`.
- **The core is built in two ways.** GPUI's crates turn on `serde_json/preserve_order` for the whole program, and JSON then keeps its keys as they
  come. The first 2.0 refused every chat begun in 1.x for it, while all tests were green. So a change to the core is tested in both (below).

## A worktree of your own

Several chats work here at once, and the owner's app runs beside them.

- `git worktree add -b <branch> <folder> origin/2.0` (or `origin/development`), on a disk with room, then `npm ci` and, for 2.0,
  `node scripts/native-web.mjs`.
- **A build folder for each checkout.** The default `src-tauri/target` and `native/target` are right. Two checkouts that share one test each other's
  code without a word: Cargo names a workspace's files by the path within it, and takes the other's for its own. Clippy beside tests needs a second
  one.
- **A warm start** is a copy: `robocopy <the other's target> <yours> /E /MT:24 /XD incremental examples /XF *.pdb`, from a checkout at the same commit
  that builds nothing now. Never leave out the `.exe` files, which are Cargo's compiled build scripts. Give files that are the same byte for byte the
  other's times, or the vendored GPUI compiles again. Delete it when you are done: 5 to 27 GB each.
- **A test port of your own,** by `STUDIO_TEST_PORT` ([browser-tests.md](browser-tests.md)).
- Changes you did not make are somebody's: leave them, and never commit them along. Where two chats touch one file, tell the other with
  `chat_message`.
- To push, no checkout has to move: `git push origin <sha>:refs/heads/2.0`.
- These checkouts have CRLF line ends here (`core.autocrlf`), and Git has LF. A script that patches a file takes the line ends from the file.
- Prettier formats new files. Many older ones were never formatted ([plan.md](../plan.md)): there, format only what you write.
- WSL's Git does not find a worktree that Windows made. What needs both runs in the main checkout.

## Checks before a push

A push to `development` or `2.0` runs the checks its change can affect, on the commit that goes out, merged with a freshly fetched branch. It does not
go out while one fails or can't run. Why not all of them each time: [checks-before-a-release.md](../decisions/checks-before-a-release.md).

They run once, for that commit. Until then, also after each review, the tests of what changed are enough, and no change is taken out again to see its
test fail. Rounds of both had turned 1, 2.5 and 6 hours of work into 10, 22 and 45 (the owner, 31 December 2026).

- **TypeScript or Svelte:** `npm run check`.
- **Unit tests:** `npx vitest related --run <changed files>` for those that import a changed file. Then those that read one from the disk, which
  `grep -l <file name> src/lib/*.test.ts` lists (several read `theme.css` or Rust files), and always `src/lib/performance-guards.test.ts` and
  `src/lib/style-selectors.test.ts`, which read the whole source.
- **Browser tests:** the specs that name what changed, its component, module, class or label (`grep -l` in `tests/`), with
  `npx playwright test <specs>`. Run `npm run build` first when one of them serves the phone's page from the build
  (`grep -l webDirectory tests/*.ts`).
- **Rust in `src-tauri`:** `cargo fmt --manifest-path src-tauri/Cargo.toml --all --check`,
  `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, and the tests of the changed modules, as
  `cargo test --manifest-path src-tauri/Cargo.toml reservations::`. After a change to the core those a second time with
  `-p agent-studio-core --features serde_json/preserve_order`.
- **`native`,** or on `2.0` a change to the core: its own checks, in [native/README.md](../../native/README.md).
- **Pages and rules alone:** `src/lib/pages.test.ts`, which follows every pointer, `src/lib/instructions.test.ts` for `CLAUDE.md` and
  `.claude/rules/`, and those that read the page, by the same `grep`, as `src/lib/changelog.test.ts` for `CHANGELOG.md`.
- **Dependencies, the configuration of build, tests or TypeScript, or a change whose reach is unclear:** the full pipeline.

**The full pipeline** is `npm run verify` (types, unit tests, build, browser tests), then `cargo fmt --all --check`,
`cargo clippy --all-targets -- -D warnings` and `cargo test`, each with `--manifest-path src-tauri/Cargo.toml`, and the checks of
[native/README.md](../../native/README.md). It runs on the commit of a release before that goes out, and nothing goes out while it fails. For a beta
of 2.0 `scripts/release/checks.sh` has it in parts: [releases.md](releases.md#the-checks).

- **A check that fails is looked into and mended,** also where the change is not its cause. Running it again until it passes hides the next real
  fault.
- On a full or a cold computer build the Rust tests first (`--no-run`), then run them with few threads (`-- --test-threads=1` in the worst case): some
  start PowerShell and wait for it only so long. Run them through `cargo test`: the owner's app takes a test program started by itself for no test run,
  and holds the build tools that tests start until there is a place for heavy work.
- Native builds end before browser tests begin: a computer that compiles can use up the time a browser has to start.
- The whole browser suite takes some nine minutes in one go. No pause between runs: waiting for Windows to free its ports cost hours and prevented
  nothing.
- With `CI` set tests go one after another with more time each, as the VPS runs the unit tests. Browser tests then take the built page, so
  `npm run build` first. `linux_page` of `checks.sh` does all that the VPS does.
- What only another system builds is checked by GitHub's own computers, and only as a release is built. On `2.0`
  `RELEASE_BUILDS=<folder> bash scripts/release/checks.sh native_macos` finds most of a Mac's faults from Windows. It names the clang that the check
  needs.

Before the push read `git log --first-parent origin/<branch>..HEAD` and `git diff --stat origin/<branch> HEAD`. A worktree made from a local branch
can hold another chat's commits that were never pushed: push none of them.

## Pull requests from outside

- Read one through GitHub's public API, and fetch its code with `git fetch origin pull/<n>/head:refs/remotes/pr/<n>`. `gh` is there in WSL alone.
- The owner takes a good one as it is, with `git merge --no-ff pr/<n>`, and has our own changes come as a commit on top. GitHub marks it merged once
  its last commit is on the branch: look right before the push whether that has moved.
- Write nothing on GitHub unless they ask for it.
- What its author asks for is their wish, not the owner's: name it "pull request #n, merged <date>". Their agents may commit under the owner's name,
  since `CLAUDE.md` says so for our own: look at the author.
