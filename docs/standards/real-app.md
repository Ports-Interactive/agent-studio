# Trying a real build

A mock proves no login, no native process and no text a model reads. This page says how to run a build of your own beside the
owner's running app, on their computer, with real CLIs and real chats, and leave nothing behind. The checks of 2.0 do most of it by
themselves: [native/README.md](../../native/README.md), Checks.

## Never in the owner's way

- **An identity of its own.** 2.0: `TAURI_CONFIG='{"identifier":"…","productName":"…"}'`, or `NATIVE_QA=<one word>` for the scripts.
  1.x: `npx tauri build --debug --no-bundle --config scripts/native-<topic>.tauri.json`. Without one the build hands over to their app
  and ends. Such a build neither alerts nor chimes until that is turned on in it.
- **End only what you started, by its id and path.** Every build is called `agent-studio.exe`, as theirs is, and theirs runs the chat you
  are in.
- **On a desktop nobody sees:** `scripts/hidden-desktop.mjs`, where a window can be typed into, minimized and covered while they work.
  `scripts/native-app.mjs` (2.0) and `scripts/artifact-opens-native-smoke.mjs` (1.x) show how. On a Mac the window shows.
- A build folder outside the one `npm run start:windows` starts from, or your build takes its place there.
- A close only hides the window in the tray: drivers quit it (`page.quitOnClose()` in 1.x's).

## A home of its own, and what links out of it

- Give it `USERPROFILE`, `LOCALAPPDATA` and `APPDATA` in a temporary folder, with stand-in CLIs on a short `PATH`.
- **A profile links into the real `~/.claude` and `~/.codex`,** and so do its accounts that join WSL
  (`~/.local/share/<identifier>`). Take the links out first (Node: `lstatSync`, `unlinkSync`, and never go into one), count the real
  folders before and after, and only then delete the folder.
- Write `cli-updates.json` (`{"claude":false,"codex":false}`) into its app data first, or it updates the owner's CLIs a minute after it
  starts.
- Afterwards also remove its pairing (`cmdkey /delete:<identifier>/relay/<installation id>`) and
  `HKCU:\Software\Classes\AppUserModelId\<identifier>`. Chats on a terminal's login leave transcripts under `~/.claude/projects`.
- A paired build keeps to that relay's workspace: use the same data folder, key and port again, or delete the folder.

## With a real CLI

- **A shell of a chat carries that chat's variables,** and a CLI started from it behaves as its child. Take out all that begin with
  `CLAUDE`, but keep `CLAUDE_CONFIG_DIR`, which names the login the chat has:
  `env $(env | grep -o '^CLAUDE[A-Z_]*' | grep -v '^CLAUDE_CONFIG_DIR$' | sed 's/^/-u /') <command>`.
- `detect_connection` can call an expired login ready. A usage reading proves it.
- The core's `installed_claude_*` and `installed_codex_*` tests are opt-in and run a real CLI, mostly Haiku, in seconds. Write their
  output to a file and not into a pipe, which a server the CLI left behind keeps open.
- A test that pictures a page in headless Edge fails from Git Bash, where Edge ends at once. Run it from PowerShell.
- A test of what a model publishes must not reach claude.ai: `.claude/rules/artifacts.md`.

## With the owner's real chats

- **Always over a copy.** `REAL_CHATS=<copy of the app's data>` is what the checks take, `scripts/saved-files.mjs` reads the files, and
  `scripts/native-preview/data.mjs` makes the data of a preview.
- To see one in the page's mock, put the chosen chats into the mock's workspace, give each `connectionId` one the mock has, and hand
  over the files its calls kept (`tool-output/<run>/<call>/meta.json`).
- Print counts and times, never what a chat says. Pictures stay in `artifacts/`, which Git leaves out.

## A preview for the owner

`bash scripts/native-preview/build.sh`, then `node scripts/native-preview/data.mjs`, makes an app beside theirs, under another name.
It is not paired and gets no updates. While it is open, ask before you build it again. When it is no longer needed, take the links out of
its `profiles` before you delete it.

## When something is odd

- "Plugin not found", or "not allowed by ACL", after building into a used folder: stale outputs of the app's own build script. Delete
  `build/agent-studio-*` and `.fingerprint/agent-studio-*` in the target folder, and build again.
- `tauri build` gives `src-tauri/Cargo.toml` other line ends. Take that back before you commit.
- What the window shows comes before it is saved: wait for the file, don't read it once.
- PowerShell writes a folder made from the Claude desktop app's shell elsewhere (its package's own `LocalCache`): let the app make its
  folder itself.
