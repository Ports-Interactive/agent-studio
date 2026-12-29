---
paths:
  - "src-tauri/core/src/{shared_context,linking,profiles}.rs"
  - "src-tauri/core/src/wsl-share.sh"
  - "native/src/connections/matrix.rs"
  - "docs/decisions/accounts-share-by-links.md"
---

# Accounts that share the computer's context

`linking.rs` has which files are shared, docs/decisions/accounts-share-by-links.md why by links.

- An account of its own shares the computer's instructions, memories, skills and MCP servers unless its user says otherwise. **Its login, its MCP sign-ins and its account state never go along.**
- Claude's profiles, and Codex's on this computer, are folders of links into the CLI's own directory, so that the app, the terminal and the desktop apps read and change the same files. **Never delete a profile's folder without taking its links out first.**
- Codex keeps its threads, memories and databases to itself: a link would split a database from its journal.
- Link before any CLI of the profile starts, and never replace a file: identical copies go, others are kept in the profile's `before-sharing`.
- The files among them need Windows' consent, asked once a run for all accounts, and again for one added later. The helper that makes them takes ids and works the paths out itself, and refuses a shared folder outside the user's own and any link on the way. A no is not asked again in that run but for a new account: the account then keeps its own.
- One source for each account, and no chains. A source that is gone never costs the account its login or its usage.
- A link inside WSL cannot be followed from Windows: read those files in the distribution.
- Background work with limited rights inherits none of it.
