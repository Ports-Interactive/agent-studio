---
paths:
  - "src/lib/{usage,usage-cache,usage-limits,live-usage,pace,shown-limits,auto-continue,limit-resets}.ts"
  - "src/lib/components/{UsagePanel,AccountUsage,QuotaBars,PaceIndicator,CreditUsage,LimitMark}.svelte"
  - "src-tauri/core/src/{usage,live_usage}.rs"
  - "src-tauri/core/src/protocol/usage_limit.rs"
  - "src-tauri/core/src/sends/limits.rs"
  - "native/src/usage/*.rs"
  - "native/src/usage/state/**"
  - "native/src/composer/limits.rs"
  - "native/src/model/{limits,live_usage,rounds}.rs"
  - "docs/promises/usage.md"
---

# Usage and limits

**A reading.**

- What is missing is unknown, never zero. A limit a reading does not report is hidden, for every provider and window (the owner: "Make it generic so it works for everything").
- One belongs to the very account that was asked. An update that names some limits hides none of the others. A Codex process in WSL signs in with the borrowed login as it starts, which is no change of account.
- The last one stays, with its colors and pace, while a newer one is under way. A failed or old one has no pace.
- Looking never spends a credit, and **no check ever redeems a real one**, which cannot be taken back: play that answer with a program of your own. Redeeming a reset asks first, by the account's name, and uses one key for its retries.
- The context meter goes by what the provider counted of the latest request, never by a turn's total or a draft.

**Pace** compares use with even use. A limit longer than a day is shared out by days that end at its reset's hour (the owner: "it should be calculated per day"), a shorter one by the time gone.

**How it shows.**

- In the page bars with two colored parts, the use and the even-use guide: green below, orange and red past it, without a marker, a label or a row for the guide. In 2.0 one fill in the color of its pace, with a mark at even use.
- They stand by the message box, and a press leads to resets and advice. The page shows context as tokens against its window, 2.0 as a share, in the form its reader chose. No refresh button, no next-request estimate, and no border or ground around the arrows of the pace.
- The Agent picker shows each account's limits in one row, a column for each kind, and keeps its width while readings arrive.
- Credits show two decimals, cut and not rounded, with dollars at 0.04 a credit. Never take that for what a chat cost.

**A chat a limit stopped.**

- It shows the provider's own line in a card after its work, and Switch account. That line is never the answer.
- It goes on by itself a minute after the limit resets, on the computer that runs it, unless its user cancels, writes, or retries. Forks, conflict copies, workflow chats and compactions never do.
- **One its user archived or snoozed meanwhile never goes on by itself** (the owner's words): it waits under Limit reset, in 2.0 under Back again, to be continued or dismissed. The app's own move of chats to History as it starts leaves such a chat in use.
- Until the limit lets go it shows a disc with the share of the wait that is left, in 2.0 of its last five hours, and counts as pending nowhere.
- `limit-resets.ts` is read by the relay too, so it imports only what runs there.
