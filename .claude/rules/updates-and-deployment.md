---
paths:
  - "src-tauri/core/src/{cli_updates,server}.rs"
  - "src-tauri/core/src/server/**"
  - "src-tauri/server/**"
  - "src/lib/server-start-cases.test.ts"
  - "scripts/server-native-smoke.mjs"
  - "src-tauri/src/updates.rs"
  - "src/lib/{app-updates,cli-updates,changelog}.ts"
  - "scripts/{release.ts,native-package.mjs,native-updates-smoke.mjs,updates-native-smoke.mjs}"
  - "scripts/release/**"
  - "scripts/vps/**"
  - "src/lib/components/{AppUpdates,AboutSettings,CliUpdates}.svelte"
  - "native/src/settings/{about,app_updates,cli_updates,changelog}.rs"
  - "native/src/updates/**"
  - "CHANGELOG.md"
  - "docs/standards/{releases,vps}.md"
  - ".github/workflows/**"
---

# Updates, releases, the VPS and the server

docs/standards/releases.md has how a release or a beta is made, docs/standards/vps.md the VPS.

**Publishing.**

- **Only when the user asks for that very release.** A yes to a message with several offers is none: a release was once made by mistake that way. So never offer one beside another question.
- `scripts/release/publish.ts --publish` publishes a beta from this computer, and a push to `main` a stable release that GitHub builds. A push of an unpublished version to `beta` has GitHub build and publish that too. Installed apps fetch all of it by themselves, and the VPS installs it. No hosted job tests it, so the full checks run on that very commit first.
- What goes out is built of the commit alone, in a copy of its own, never carries a path of whoever builds, and is signed only as it is published: nothing a build runs has the key.
- `2.0` goes to `beta`, `development` to `main`. A push without a new version publishes nothing, but for a beta that becomes stable as it is.
- **A published release is never replaced.** A broken one gets a new version after it.
- 2.0 publishes nothing on `main` while it leaves out macOS and Linux: a stable release updates every one of those copies. A copy on Beta that the newest beta has no package for follows Stable.
- The signing key is in no repository, and a new one would cut every installed app off from updates. The public one and the feed stand in `src-tauri/tauri.conf.json` and `native/tauri.conf.json`, always the same.
- Never create a repository or a fork at `simpx-tech/agent-studio`: copies up to 1.4.8 still ask that address, and GitHub leads them on only while nothing is there.

**Updating.** Check the signature and the version it signs before an update is offered. Installing waits for replies here and saves first. A version never goes back by itself. The installer closes every program of its own name, so a test needs an identifier, product name, program name and key of its own (`native-updates-smoke.mjs`, `updates-native-smoke.mjs`).

**About.** The changelog is `CHANGELOG.md`, whose newest section must match the app's version and becomes the release's notes: edit it for its readers before the commit. The app's updates stand there (the owner's words), the CLIs' on This computer.

**The VPS** installs each release by itself, and follows the betas.

- It takes only what the trusted key signed for that version, builds and tests it apart from any data, tries it on a copy of the data, and goes back by itself when it fails. The relay waits for replies that run, two hours at most, since they go on without it. The host waits until it runs none, with no limit (the owner's word).
- Each step is written down before it is taken and can be done again. A check fails on evidence alone, a process that ended or stands still, and never by a time limit: thirty seconds once rolled back two good releases on a slow day.
- Release code never changes the updater, which root owns. `update.ts` and `release.ts` have no static import of `src`, which the VPS's updater lacks. Try a change with `node scripts/vps/smoke.mjs`, which runs it in its own unit: that keeps folders from it which a run by hand as root sees.
- **Send it a script from a file** (`bash -s < file`), never by a here-document: one that ended early had production run the text of a page.

**The server host** is the core alone: no window, display or webview, and none may come back. It archives no chats, alerts nobody and never updates itself. Its rules at the start stand twice, `src-tauri/core/src/server/` and the page's: `server/differential_tests.rs` compares them.

**The CLIs' own updaters** update them, never a download of ours, and a Codex that a package manager replaces in place waits until none of it runs. Antigravity's own is switched off on Windows, where it opened a console window. An update of a CLI takes hold with a chat's next reply.
