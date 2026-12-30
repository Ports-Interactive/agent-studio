# Claude's pages go to claude.ai, and open inside the window

Holds since 3 November 2026, inside the window since 29 October.

**What was decided.** A Claude chat publishes each page to claude.ai at once, with Claude Code's own tools, and makes every change on that same page.
On Windows it opens beside the chat, in a claude.ai session of its own for each account. Codex, which has nothing like it, shows its pages in the app.

**Why.** The owner: "the agents are preferring to make modifications locally instead of publishing the artifact right away and making modifications on
top of it, it should be the default behavior (that's what happens in claude code desktop)". And, before that: "When creating artifact can you allow to
open it in-app like happens on claude code app? Right now it's opening in the chrome".

**What else was tried.**

- **One tool of the app's for both agents.** For a week in October Claude's chats showed pages as Codex's do. They could not be shared, commented on
  or opened elsewhere, and Claude Code had tools for all of that already.
- **Publishing only when asked.** For two weeks after that. Pages stayed local files, and their changes with them.
- **The page in a frame of the window.** claude.ai refuses to be framed. So it has a browser of its own over the panel's place, outside Tauri, where
  nothing that it loads reaches the app.
- **One session for all accounts.** A page is private to the account that published it, so another account would only be told that there is none.

**What follows.** The user signs in once more for each account. The browser is Windows' own. On a Mac 2.0 has WebKit's views do it, with a store for
each account, which macOS has since 14; everywhere else such a page opens in the user's browser. Claude Code offers these tools to other programs only
by a switch that it documents nowhere, and has changed them once already, from built-in ones to those of a server: when cards stop coming, look there
first.
