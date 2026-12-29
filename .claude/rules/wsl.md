---
paths:
  - "src-tauri/core/src/wsl.rs"
  - "src-tauri/core/src/wsl-*.sh"
  - "src-tauri/core/src/folders-wsl.sh"
---

# WSL distributions

Each distribution is a computer of its own in the app, managed from Windows: no second app and no pairing inside it.

- **A folder in a distribution runs inside it,** with its Linux CLI and an account connected there. Never fall back to another computer, distribution or account.
- Arguments go as data to fixed scripts, prompts on stdin. Call `wsl.exe` with `--exec`: after `--` a script's variables come empty.
- A stop ends everything the launch started, found by its `AGENT_STUDIO_JOB`, and never the distribution. Only its user ends one, from its menu, after a question. Looking for a distribution's CLIs starts it.
- No credential is copied in. Codex borrows its Windows login in memory; a Claude account signs in once in the distribution.
- The accounts of Windows join a distribution by themselves once a CLI is there. One removed there, or named otherwise, never comes back by itself.
- What stands in Windows' PATH is no Linux installation. A failed look is "unknown", not "missing". A CLI is installed only at a press.
- **A distribution that starts nothing is named, not waited for in silence:** the reply says after ten seconds that it waits, ends after two minutes with what to do, and Stop ends it before.
- The scripts keep LF endings (`.gitattributes`, `wsl::embedded_script`): with CRLF every command fails.
