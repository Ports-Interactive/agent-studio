# Agent Studio

A desktop app in which one person works with many AI agents at once: Claude, Codex and Gemini, through the CLIs they are signed in to. A page for the phone, a relay and a server that runs chats belong to it. **It is released and in use:** whatever changes, its users' chats, drafts, settings and sign-ins come along.

| | 1.x, stable | 2.0, in betas |
| --- | --- | --- |
| Branch | `development`, released from `main` | `2.0`, released from `beta` |
| Window | a Svelte page in Tauri: `src/`, `src-tauri/src` | drawn in Rust with GPUI: `native/` |

Nearly all work is on `2.0`. Both windows stand on one core, `src-tauri/core`, which does what the app does and knows no window. `src/` is also the phone's page, and on `2.0` nothing else: what 1.x's window shows is on `development`. `relay/` is the relay, `src-tauri/server` the server.

## How to work here

- Work in a worktree of your own, from the newest `origin/2.0` or `origin/development`, with a build folder and a test port of its own. [docs/standards/development.md](docs/standards/development.md) has how.
- The rules of an area are in `.claude/rules/` and load as you touch its files. What an agent has to know there goes into them, or into a test, never into notes of one account. Keep them short: `src/lib/instructions.test.ts` holds how much a file may load.
- The owner's principles, their list of good interfaces and the steps for each kind of work stand in `~/.claude/rules` and `~/.claude/skills` on their computer. If they are not in your context, say so: this computer lacks them.
- [docs/README.md](docs/README.md) is the map of the pages: what is promised to users, why things are as they are, how to work here. [docs/plan.md](docs/plan.md) has what is next, the known faults, and the choices the owner has not confirmed.
- The owner runs the newest beta of 2.0. Before you look into a report, see which version runs and whether `origin/2.0` has the mend already ([docs/standards/diagnostics.md](docs/standards/diagnostics.md)).

## Run it, see it, test it

- 1.x: `npm ci`, then `npm run tauri dev`. Its tests: `npm run check`, `npx vitest run`, `npx playwright test`, and `cargo test --manifest-path src-tauri/Cargo.toml`.
- 2.0: `node scripts/native-web.mjs`, then `cargo run` in `native/`. [native/README.md](native/README.md) has its checks, its pictures beside the design and the real windows on a desktop nobody sees.
- Give a build of yours an identity of its own, or it hands over to the owner's running app. Every build is called `agent-studio.exe`, as theirs is: end only a process you started, by its id. [docs/standards/real-app.md](docs/standards/real-app.md) says how to try one with real CLIs, chats and logins.
- A mock proves no login, no native process and no text a model reads.

## Speed

- 2.0: 4 ms for a frame, at 240 Hz in 4K. At most 1 frame of 100 is late while text scrolls, 2 while visuals or videos come and go. A chat of any length draws in 12 ms in the middle and 30 at most.
- The page: no task over 100 ms at rest, 150 ms while one selects or a reply streams, 250 ms as Connections opens.
- The window's thread never waits, and nothing copies the whole workspace. [docs/standards/performance.md](docs/standards/performance.md) has what was slow and how to measure.

## What always holds

- **No limit on what is the user's:** nothing caps the size, number or duration of their content and work below what the computer, the system or the provider refuses, and nothing cuts it short without a word. What stays: the relay's limits before a sign-in, timeouts that notice something dead, locks, caches, pacing, and shortened labels.
- **Logins belong to the CLIs.** Never read a Claude credential. Never save, log, send or export a token.
- **What stands twice, in Rust and in TypeScript, changes together.** The tests that compare the two never run by themselves, so a green `cargo test` says nothing of them: the head of each `differential_tests.rs` says how to record the cases and run it with `--ignored`.

## Landing

1. Run the checks your change can affect, on your branch merged with a fresh `origin/development` or `origin/2.0`: [docs/standards/development.md](docs/standards/development.md#checks-before-a-push). A check that fails is looked into, never just run again.
2. Take the landing turn (`pc_reserve` with `landing: true`) and fetch again. If something came, merge it and run what it can affect. Look through `git log origin/2.0..HEAD` for commits that are not yours.
3. Push, and give the turn back at once. **Only what the owner approved lands:** what they asked for, picked or said yes to. That needs no further word, unless it is an experiment or they asked to test it first. Everything else stays on its branch until they say yes, however finished it is. **A beta or a release goes out only when the owner asks for that very one** ([docs/standards/releases.md](docs/standards/releases.md)), and never force-push.

Commit as Vinicius Portela <vinicius.portela.stm@gmail.com>. What was checked goes into the commit's message. Where a merge conflicts in a page of `docs/` that is gone, let it go, and put what was new in it where [docs/README.md](docs/README.md) says.
