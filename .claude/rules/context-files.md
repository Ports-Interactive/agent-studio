---
paths:
  - "src-tauri/core/src/context_files.rs"
  - "src-tauri/core/src/context_files/**"
  - "native/src/usage/page/context/**"
  - "native/look/context.css"
  - "native/pictures/mock/context.mjs"
  - "scripts/native-context-smoke.mjs"
---

# All that agents are told, in one place: Context on 2.0's page Usage

Every instruction file, rule, skill and memory of a computer's Claude Code and Codex, with its use, its size and what can be done with it. The owner's picks: Starts, Files, Map and Web (1A with 1B and 1C), a file that opens at the side with how it came to be (2B), To tidy up with an agent that proposes before anything changes (3B and 3C), as a tab of Usage (4B).

**The core knows the files,** the window only what it was answered (`manage_context_files`). A computer answers for its own environments.

- One file is one, by whichever path it was used: links, accounts that share a folder, worktrees, `/mnt/c` and `//wsl.localhost` (`keys`).
- Use is counted in chats, not in calls. Until every chat was read once, nothing is said to be unused. What a deleted chat used stays, without its title and words.
- What a chat starts with is measured from the CLIs' own records, not added up. Sizes are tokens as the models of 2026 count them, fitted over real files: a quarter of the letters is a third too little.
- A disk that is away and a file that cannot be read are errors, never "gone". What is wrong with a file is told only where that is known.

**What was seen is what goes.**

- A change carries the version its reader saw, is refused where that is another by now, and is looked at once more right before it is made. Of several said yes to at once each is.
- How to take a step back is written down before it is made (`context-undo`, kept a month). What belongs together is made whole or not at all, and is taken back so.
- Never change a file that is a link, or one behind a link further down than the folder of its kind. That folder itself (all skills, rules or memories, a project's `.claude`) may be one: people keep theirs in a repository.
- Two edits of a whole list are never put together line by line: that was tried, and lost or doubled lines. Lines that go and come with a memory may be taken back in any order (`lists_come_back_to_the_letter`).
- Switches are the CLIs' own settings. Change that one field and leave all else as it stands. Go by what a skill is called now, and refuse a pattern that would leave another file out.

**What an agent proposes** (`propose`) is made on copies of the files in a folder of the app's own.

- It never changes the files themselves (`keeper`): each of its commands and writing tools is asked about first. Refuse what writes outside its folder, by whichever path, variable, link or script, and what has somebody else work. Where nobody can ask, such a chat does not run.
- What code hands a path to counts as writing, unless its name is among those known to only read (`script::READS`): a list of what writes never ends.
- Finding out has to stay free. For whatever is refused or let through wrongly add a case to `keeper.rs`, `script.rs` or `expression.rs`, and hold a change of it to commands agents really ran.
- A script that finds its files by itself still gets around it: what it wrote is told beside its proposal (`strays`).
- A change that lacks a part its agent named says so and cannot be made. Nothing is made while that agent replies.

**The window.**

- "Less at every start" is said only of what every start has.
- What is known to be another file stands until it is read again, and cannot be pressed. A press held on a button never means another file than the one it showed.
- What its reader wrote and did not save is led to by **Not saved**.
- In the web a dot is where the pointer is at once, what rests is not drawn again while one is dragged, and as the files are read again each project keeps its place. Look at it over a real computer after a change (`CONTEXT_LOOK`, `CONTEXT_OUT`), and time it with `a_web_of_thousands_is_drawn`.

`node scripts/native-context-smoke.mjs` has a real Claude propose a change in a real window. It shows the owner's real files: press nothing but what is of its own project.
