---
paths:
  - "src/lib/{artifacts,artifact-records,published-artifacts,claude-pages,page-scroll,side-panels}.ts"
  - "src/lib/artifact-preview.html"
  - "src/lib/components/{ArtifactViewer,ClaudePageViewer}.svelte"
  - "src-tauri/core/src/{artifacts,page_preview}.rs"
  - "src-tauri/src/claude_pages.rs"
  - "src-tauri/core/src/providers/{artifact_tool,published_artifacts}.rs"
  - "relay/artifact-preview.ts"
  - "scripts/artifact-opens-native-smoke.mjs"
  - "native/src/panels/{artifact,cards,opens,reports}.rs"
  - "native/src/web/site.rs"
  - "native/src/text/artifacts.rs"
---

# Artifacts

**Where a page comes from.**

- Claude publishes to claude.ai with its own tools, right away, and makes each change on the same artifact (the owner's words). Codex has `show_artifact`. A named fence is for whoever has neither. A fence that is a page shows as its card, also while it is being written.
- The CLI publishes with its own login and decides whether it may. Agent Studio reads no credential and calls nothing of claude.ai.
- A login has those tools built into the CLI, or as its server `claude-artifacts`, and never both: read either. Cards come only from a successful call of the chat's own agent.

**A page is somebody else's program.**

- It runs in a sandbox with an opaque origin and never in the app's own document. It gives the app no commands: only where its reader scrolled, checked by frame and token.
- `PAGE_CSP` is the same in the app and for browsers (`csp.test.ts`): scripts from three hosts, fonts from Google, nothing else. Only the path in a call of the chat's own agent is ever read for one, once, and it is not kept.
- A claude.ai page has a WebView2 of its own outside Tauri, with a profile for each account, so that nothing it loads reaches the app. On a Mac 2.0 shows it by WebKit, with a store for each account, from macOS 14 on; before that, and in 1.x there, it opens in the browser.

**When one opens by itself** (the owner's words).

- As the reply makes it, changes it or makes another, beside its own chat, without taking the focus. One its reader closed opens again with the next version. One they put something else in the place of stays away until they close that, and in 1.x until they write.
- It never covers what they are doing: without room beside the chat it waits as its card. 1.x opens it over the chat only while they follow the reply at its end and nothing is written.
- Only the windows that hear the reply open it. A browser opens at most one tab for each.
- An open page shows the newest version, whichever reply, chat or device published it.

**Traps of the panes.**

- A pane starts without holding the window's thread: start the account's WebView2 first and see it answer, and only then make the pane. One account's broken browser once held the whole window for 65 seconds.
- Never let wry drop a child webview: that also removes the hook that keeps the window's own page at its size.
- In the page, the clean-up of an effect reads no prop and no `$derived`: Svelte 5.57 works them out once more as they were, and the next chat's cards opened nothing.
- `diagnostics/claude-pages.log` tells what each pane was asked and did.

**A test must not reach claude.ai.** Two did, though a guard stood there: what they made cannot be taken back from here.

- Refuse every tool that reaches outside, not only the one under test, by a `PreToolUse` hook written into the command itself: one that fails in any way but exit code 2 lets the call through.
- Prove the refusal on the very same launch, with a publish of a file that does not exist, before any prompt that could publish. Keep no test that publishes when its guard fails.
