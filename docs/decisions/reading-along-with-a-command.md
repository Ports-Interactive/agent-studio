# What a command prints is read along, with nothing between the command and its CLI

Holds since 26 December 2026, in 2.0, and on the phone where the computer of the chat runs 2.0. 1.x shows what a command printed once it ended.

**What was decided.** Whoever opens a command that still runs reads what it prints. Nothing is put between the command and its CLI for that: Claude
Code has a command write into a file anyway, and Codex hands on what it reads. The app only reads along, and only while the command is open on a
screen somebody sees. Since 2.0.6 a run of tests in sight is read without being opened, for its tests to be counted as they end.

**Why.** The owner asked for it with a condition: "I just want to know if I could see what the command is outputting in real time and if that can
affect the performance of the command itself". So that came first, measured before it was built. Eight pairs of runs each, on the reserved computer
with 32 cores:

| Command | Alone | Read along |
| --- | --- | --- |
| 400,000 lines, as fast as it can | 814 ms | 808 ms |
| A line every 4 ms, a core at work | 1,333 ms | 1,328 ms |
| All 32 cores at work, 1,280 lines | 1,145 ms | 1,119 ms |

All of it lies within what two runs differ by anyway. The reader took about one hundredth of a core. The window that shows a command printing 250
lines a second took 0.15 of a core more.

**What follows.**

- The file is opened for reading alone, in a way that lets the CLI still delete it, which Claude Code does as the command ends.
- The reader rests between two looks, and longer the longer the last answer took to take in. The window draws the lines in sight alone, however many
  there are.
- A command nobody has open is not read at all, but for one that runs tests and whose line is in sight. What it printed is its result, as ever, and
  what was read along is saved nowhere.
- **Tests are counted from the lines of the programs the app knows,** each line once and off the window's thread (`native/src/work/tested.rs`). Each
  program has a reader of its own, by what it prints into a pipe, since one's mark for a test that failed is another's for one left out. One
  that prints only at its end, as behind `| tail`, is measured by how long it took the last time. What a program sums up itself is the last word.
- Where the file of a command is not found, its lines come with its end. That is no reason to have commands write somewhere else.
- It costs the agent no tokens.
