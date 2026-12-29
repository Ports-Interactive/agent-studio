---
paths:
  - "src/lib/{markdown,code-blocks,link-marks}.ts"
  - "src/lib/growing-text.svelte.ts"
  - "src/lib/components/{ToolActivity,SubagentPanel,ProposedPlan}.svelte"
  - "src-tauri/core/src/{site_icons,console}.rs"
  - "src-tauri/core/src/console/**"
  - "src-tauri/core/src/console-*.sh"
  - "relay/icons.ts"
  - "native/src/text/**"
---

# Markdown, links and code blocks

- **Nothing a reply writes becomes a control.** Sanitize after highlighting, keep HTML snippets inert, and never let `<div>` or `<button>` through: Copy and Run are added afterwards in place of a mark of this window's own, and act on the block's own code.
- **Site icons on links** are read from the linked site, or from where the beginning of its front page says that the icon lies, bounded, checked as real image bytes, and kept in memory on the computer that shows them: never saved, synced or sent with a prompt. The phone gets them through its relay, which refuses its own network before and after redirects, as the desktop does not yet. In the page a mark is a class that one stylesheet rule fills in, never an image element in the Markdown.
- **Wide code and tables scroll in their own boxes** and never widen the reply. In the page, a grid that holds rendered Markdown states its column as `minmax(0, 1fr)`: an `auto` column counts a `pre`'s longest line.
- **Text still being written** is drawn in the page by `growing` (`growing-text.svelte.ts`), which changes only what differs, never by `{@html}`: that makes every element anew at each word, which loses a selection, a sideways scroll and a press on Copy. Give it HTML kept in a `{@const}` or `$derived`. It draws with the page (`$effect.pre`): an attachment or `$effect` never runs after another one failed, and the text stayed blank.
- **Run** opens a console on the chat's own computer, in the chat's folder, and leaves it at its prompt. It is offered only in the desktop window of that computer; anywhere else a block only copies. No confirmation.
  - The code is data: it goes into a file, and never into a command line. The host works the folder out by itself and takes no path.
  - It refuses a missing folder, a network folder for Command Prompt, and code with characters a block cannot show (controls, zero width, bidirectional).
  - Git Bash runs POSIX blocks on Windows, never the `bash.exe` of PATH, which is also WSL's. `wsl.exe` reads its options with their quotes, so a distribution's name goes there bare.
  - The console is the user's: read nothing back, never close it, and save nothing about it.
- Only a fence that names its shell can run, so every chat agent is told to name each fence's language (`console::GUIDANCE`).
- In 2.0 Markdown is read as `marked` reads it and code colored as highlight.js colors it, both ported. `native-text.test.ts` records 1.x's own answers for it.
