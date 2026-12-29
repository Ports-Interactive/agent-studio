---
paths:
  - "src-tauri/core/src/screens.rs"
  - "src-tauri/core/src/screens/**"
  - "src-tauri/core/src/screen-run.sh"
  - "src/lib/{screens,screen-groups,screen-drag,screen-preview,kit,frame-look}.ts"
  - "src/lib/kit/**"
  - "native/src/screens/**"
  - "native/web/**"
  - "native/pictures/samples/**"
  - "src/lib/components/{ScreenView,ScreenTree,ScreenTreeMenu,ScreenJobs}.svelte"
  - "docs/promises/screens.md"
---

# Screens

Lasting pages an agent builds, with the commands and MCP tools they call. docs/promises/screens.md has what a user counts on. All a page can ask for is in the description of `save_screen` (`screens/tools.rs`), which is what agents read: tell of a new call there, or none uses it.

- **Nothing asks for permission** (the owner: "forget permissions, it can do anything"). Never bring an approval back.
- They stay on the computer whose CLI made them: never in the workspace, exports, sync or prompts. Their environment and folder are recorded there as they are made, never taken from a request.
- Accept a call only from the chat's own agent.
- **Values are never put into a command's text:** each is its own `PARAM_<NAME>`, and stdin is closed. PowerShell reads the script from a file, never by `-EncodedCommand`, whose errors come as CLIXML.
- **Each run is a job** that goes on whether or not a page follows it, with its output on disk until a page has its end. No limit on output, time or number; a command ends early only by the time it named itself.
- MCP calls go through the CLI of an account in the place meant, with that account's own sign-in: never a model turn, never a credential. One that is not signed in gives way to the next, and a tool's own error is the answer.
- The page has no network and an opaque origin. The window answers only the frame that shows, by its token.
- A screen that was opened stays mounted and keeps its state while something else shows, and a change of theme reaches it without loading it again.
- Groups are kept by the computer that has the screens, apart from the screens' own files: filing one never touches its page or its revision, and neither does a new name.

**The kit** (`src/lib/kit`) is what screens and visuals are drawn with, on every device.

- It reaches only a page that names some of it, so one saved before stays as it was, and a page's own class wins over it. It loads nothing into a page and changes nothing of what a page may do. A part keeps its name and its data for good, since saved pages use it. 1.x has no kit.
- Agents learn of it from one short text that goes with every request (`page_kit!`): name a part there only if they need it.
- After a change picture `native/pictures/samples/{road,parts,late}.html` in the looks (`node scripts/native-web.mjs`, then `node native/pictures/mock/samples.mjs <out>`) and run `tests/kit.spec.ts`.
