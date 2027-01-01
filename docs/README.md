# The map

These pages say what the code cannot: what is promised, why it is so, how to work here, and what is next. What the code, a test, a type or a rule in
`.claude/rules` says is not repeated. Where a page and the code disagree, the code is what is: say so, and mend the page.

| What you want to know | Where |
| --- | --- |
| What agents read before they work here | [CLAUDE.md](../CLAUDE.md), and `.claude/rules` by themselves as a file of their area is touched |
| What must stay true for whoever uses the app, and why it is so | [Promises and decisions](#promises-and-decisions): hold a change against the page of its area |
| How to run, try, measure, draw or publish something | [Standards](#standards) |
| What is next, which faults are known, what waits for the owner | [The plan](plan.md) |
| The window of 2.0 from the inside | [native/README.md](../native/README.md), [its screens](../native/SCREENS.md), [its GPUI fork](../native/FORK.md) |
| What changed for the user | [CHANGELOG.md](../CHANGELOG.md) |
| What was checked of a change | the message of its commit |

## Promises and decisions

| Promised | Decided, with why and what else was tried |
| --- | --- |
| [Chats](promises/chats.md): writing, sending, waiting, steering, drafts | [drafts](decisions/drafts-beside-the-chats.md), [messages that wait](decisions/waiting-messages-belong-to-the-workspace.md), [a steer](decisions/a-steer-is-a-message.md), [the message box of 1.x](decisions/message-box-of-1.x.md) |
| [The list of chats](promises/sidebar.md) | [folders keep their place](decisions/folders-keep-their-place.md), [the list keeps still](decisions/the-list-keeps-still-while-it-is-used.md), [how 2.0 tells what a chat does](decisions/chat-list-of-2.0.md) |
| [Replies](promises/replies.md): answers, work, code, files edited | [commands that only read](decisions/commands-that-only-read.md), [reading along](decisions/reading-along-with-a-command.md), [results stay on their computer](decisions/results-stay-on-their-computer.md), [no sub-agents asked for](decisions/no-one-asks-for-sub-agents.md), [a sub-agent opens like a chat](decisions/a-sub-agent-opens-like-a-chat.md) |
| [Questions and plans](promises/questions-and-plans.md) | [a dangerous removal stays refused](decisions/a-dangerous-removal-stays-refused.md) |
| [Files and visuals](promises/files-and-visuals.md) | [what is shown on the way](decisions/what-is-shown-on-the-way.md), [one kit](decisions/one-kit-for-screens-and-visuals.md) |
| [Artifacts](promises/artifacts.md) | [pages on claude.ai](decisions/pages-on-claude-ai.md), [they open each time](decisions/artifacts-open-each-time.md) |
| [Screens](promises/screens.md) | [they ask for nothing](decisions/screens-ask-for-nothing.md) |
| [Sessions](promises/sessions.md): what an agent keeps, another account, rewind, fork, import, compaction | [a session of the CLI's own](decisions/native-sessions.md), [rewind and fork from a copy](decisions/rewind-and-fork-from-a-copy.md), [agents stay](decisions/agents-stay-with-their-chat.md), [when a reply ends](decisions/when-a-reply-ends.md) |
| [Gemini chats](promises/gemini.md) | |
| [Usage, limits, costs and time](promises/usage.md) | [which account a new chat takes](decisions/which-account-a-new-chat-takes.md), [what is expected of a limit](decisions/a-limit-shows-what-is-expected.md), [a week by days](decisions/a-week-is-shared-out-by-day.md), [going on after a limit](decisions/a-chat-goes-on-after-its-limit.md), [what a chat used of a limit](decisions/what-a-chat-used-of-a-limit.md), [where the time went](decisions/a-moment-counts-for-one-thing.md), [how long chats take](decisions/how-long-chats-take-over-time.md) |
| [Accounts and computers](promises/accounts.md) | [no Claude login is copied](decisions/no-claude-login-is-copied.md), [accounts share by links](decisions/accounts-share-by-links.md), [the server is a computer](decisions/the-server-is-a-computer.md) |
| [Several devices, and the phone](promises/sync-and-phone.md) | [the phone holds a light copy](decisions/the-phone-is-only-a-viewer.md), [one relay for several people](decisions/one-relay-many-workspaces.md), [a file for each chat](decisions/a-file-for-each-chat.md), [work goes over once](decisions/work-goes-over-once.md) |
| [Reservations, builds and landing](promises/reservations.md) | [a place in line](decisions/reservations-are-a-place-in-line.md), [short work goes on](decisions/short-work-goes-on-before-a-measurement.md), [one ceiling for heavy work](decisions/one-ceiling-for-heavy-work.md), [builds by what they took](decisions/builds-start-by-what-they-took.md), [what an agent hears of a wait](decisions/what-an-agent-hears-of-a-wait.md), [landing one at a time](decisions/landing-one-at-a-time.md) |
| [Workflows](promises/workflows.md) | [outside any chat](decisions/workflows-outside-chats.md), [a workflow is its graph](decisions/a-workflow-is-its-graph.md) |
| [Chats that agents start and write to](promises/agents-and-chats.md) | [whose news a chat is](decisions/whose-news-a-chat-is.md), [a chat at rest goes on only where something is needed of it](decisions/a-chat-at-rest-goes-on-where-needed.md) |
| [Branches, worktrees and comparing](promises/worktrees.md) | [where a new chat starts](decisions/where-a-new-chat-starts.md), [a chat before its worktree](decisions/a-chat-before-its-worktree.md), [worktrees by turns](decisions/worktrees-by-turns.md) |
| [Context](promises/context.md): what an agent is given and what a chat holds | [told from the CLI's record](decisions/context-from-the-clis-record.md), [agents propose on copies](decisions/agents-propose-on-copies.md) |
| [Alerts, the badge and the phone](promises/notifications.md) | [the number on the icon](decisions/number-on-the-icon.md) |
| [The desktop app](promises/desktop.md): closing, stopping, starting, going back | [a cut-off chat waits](decisions/a-cut-off-chat-waits.md), [a restart saves first](decisions/restart-saves-first.md) |
| [How the app looks](promises/appearance.md) | [a theme is a few colors](decisions/a-theme-is-a-few-colors.md), [the green look and the mark](decisions/green-look-and-wing.md), [Customize is a workbench](decisions/customize-is-a-workbench.md), [a print for each line of models](decisions/a-print-for-each-line-of-models.md) |
| [Updates](promises/updates.md) | [betas beside the stable release](decisions/betas-beside-stable.md), [checks before a release](decisions/checks-before-a-release.md), [betas are built here](decisions/betas-are-built-here.md), [the server updates itself](decisions/server-that-updates-itself.md) |
| How 2.0 is made | [a window drawn in Rust](decisions/native-window.md), [one core](decisions/one-core.md), [its look](decisions/look-of-2.0.md), [its tabs](decisions/tabs-of-2.0.md), [its side panel](decisions/side-panel-of-2.0.md) |

## Standards

- [Working on the code](standards/development.md): a worktree, what is built of what, the checks before a push, pull requests from outside
- [Browser tests](standards/browser-tests.md), [trying a real build](standards/real-app.md), [reading what a CLI sends](standards/reading-a-cli.md)
- [Speed](standards/performance.md): what was slow, and how to measure
- [How the app looks](standards/design-system.md), [what the owner said of it](standards/taste.md), [drawing a part of the 2.0
  window](standards/native-window.md)
- [When something freezes, crashes or went wrong](standards/diagnostics.md)
- [Making a release](standards/releases.md), [the server](standards/vps.md)

## Writing here

- **A promise** is one sentence from the user's side, true today, with **1.x**, **2.0**, **the phone** or **the desktop** (both windows) where it
  holds in that alone. A change that adds or breaks one changes its line.
- **A decision** is a page of its own: what was decided and by whom, why, what else was tried and what spoke against it. When another takes its place,
  the old page says so in its first line and links the new one.
- **A standard** says how to do something, with whole commands. **The plan** loses a line as the thing is done.
- No logs, no dates without a reason, no lists of what the code holds. What only the reader of one file needs stands at the top of that file.
- `src/lib/pages.test.ts` fails where a page or a comment points at a file, a folder, a page or a heading that is not there, and where a page is
  missing from this map.
