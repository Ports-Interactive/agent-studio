---
paths:
  - "src/lib/{spend,claude-costs,limit-use,limit-replies,limit-thread,cost-report,time-spent,time-report}.ts"
  - "src/lib/limit-use.worker.ts"
  - "src/lib/components/{ChatSpend,CostReport,CostColumns,CostHeatmap,CostTip,TimeReport,TimeReportDialog,TimeMakeup}.svelte"
  - "src-tauri/core/src/spend.rs"
  - "src-tauri/core/src/providers/codex_usage.rs"
  - "src-tauri/core/src/protocol/time_spent.rs"
  - "src-tauri/core/src/{time_report,command_kind,command_reads}.rs"
  - "src-tauri/core/src/time_report/*"
  - "native/src/usage/{time,cost,estimate}/**"
  - "native/src/usage/page/time/**"
  - "native/src/usage/{claude_costs,spend}.rs"
---

# Costs, estimated limit use and the time report

docs/promises/usage.md has what is promised, docs/decisions/what-a-chat-used-of-a-limit.md why it is told as it is.

**Costs.**

- **The CLIs report running totals, never a reply's own cost.** Claude's go on across a process and a resumed session, Codex's across its whole thread. A reply's cost is the change since it began (`costFrom`), and unknown where the total dropped. Where its start is not known a Claude reply keeps the whole total, which may hold what its session had cost before.
- Read a Claude reply's cost through `claude-costs.ts` (`claude_costs.rs`), never its saved `costUsd`: older replies hold what their session had cost before as well.
- Codex is priced by its credits, Gemini by its list prices, and both are estimates. An unknown stays unknown and is never guessed or worked out of a subscription's limits. A new price needs a date: one changed in `limit-replies.ts` and `rates.rs` prices every older reply anew.

**How much of a limit a chat used** is an estimate, and says so with ≈. Each climb of an account's share goes to the replies that worked meanwhile, by what each cost, and never for the time they waited. A line of models weighs what the limit's own climbs show, and only where that predicted later climbs better than cost alone. It is worked out in a thread of its own, since on the window's it made it stutter, and never saved.

**The Cost report** opens on 7 days and cost, never on hours against normal (the owner's words). A color stays with its account or model whatever is shown. Hours are known only for replies that recorded their time, and a rate needs enough behind it.

**Time.**

- The ledger of a running reply gives each moment to one thing: what the reply waited on then. The user comes before everything, then a compaction, the model, hooks, its calls and sub-agents. What runs side by side shares the time.
- It is made on the computer that runs the reply, saved with it, and joins short stretches so that it stays small.
- The report is worked out as it is shown: never saved, synced or exported. Time nobody recorded says so.
- **How long chats take (2.0, Usage → Time):** an average is of the chats a person began, on the day of their last reply, and one color alone of the replies that recorded theirs. docs/decisions/how-long-chats-take-over-time.md has what went wrong otherwise.
- Its families have four hues that stay apart for color-blind readers in both themes. Check a new one against all the others.
- **The report's rules stand three times:** in the page, in 2.0's window and in the app for `time_report`. Change them together and record the page's anew for both: `UPDATE_TIME_REPORT_CASES=1 npx vitest run src/lib/time-report-cases.test.ts` and `UPDATE_NATIVE_USAGE=1 npx vitest run src/lib/native-usage.test.ts`.
- `time_report` only reads, needs no window, counts a running reply as far as it got, and shortens a line to 300 characters, since an agent reads every one. After a change to its text run the two `installed_…_reads_where_its_time_went`.
