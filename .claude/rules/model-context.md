---
paths:
  - "src-tauri/core/src/context.rs"
  - "src-tauri/core/src/context/**"
  - "src-tauri/core/src/{plugins,mcp,native_instructions}.rs"
  - "src/lib/{context,plugins,mcp,instruction-size}.ts"
  - "src/lib/instruction-dismissals.svelte.ts"
  - "src/lib/components/{ModelContext,NativeInstructions,McpManagement,PluginManagement}.svelte"
  - "native/src/context/**"
  - "docs/promises/context.md"
---

# Model context: sources, plugins, MCP servers, native prompt

- **Looking changes nothing:** no sign-in, no model, no tool, no plugin switched.
- It tells of the chosen account, computer and folder alone, by that computer's own CLI. Say what a CLI reported apart from what was only found, and never call either what a reply had read.
- **Names and states only.** Never return a configuration's body, a credential, a memory's text, an MCP server's command, address or environment, or a raw error. Nothing of it is saved with a chat, and no sign-in address, code or token is ever saved anywhere.
- The native prompt is the one exception: read on demand from the chat's own session on its computer, never by an id or path a window names, kept nowhere, cleared as it is closed. A prompt that is missing is not made up.
- Changing a live Claude session needs its idle parked process and keeps our own tools in it. A sign-in counts once the provider confirms it, never because an address came back.
- Commands and arguments stay structured. Refuse a name that is there already. On an account that shares this computer's folder, Claude's or Codex's, a plugin or a server that is added, turned off or taken out is so for every such account, the terminal and Claude's app: say so. A skill's path is checked against a fresh catalog before it is switched.
- The last reading shows at once while a new one runs, and stays with its time when that fails. In the page keep the calls out of Svelte's tracking, or each relay poll starts the reading anew.
- **Large instruction files** are warned of from 40,000 characters, and in red where an agent cuts them (`instruction-size.ts` has each CLI's own limits; an unknown window counts as the large one, so that no cut is claimed in error). Dismiss hides the large ones alone.
- The badge starts no WSL distribution and sends nothing through the relay.
