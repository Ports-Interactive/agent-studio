# Usage and reports

This independent Rust crate handles shared account readings, balancing, rate limits,
context and cost estimates. Reports derive from the open workspace. They are never
written into a conversation, exported or sent through the relay.

## Account state

The dependency `studio-usage = { path = "usage" }` needs no feature flags on
either target. Provider timestamps are UNIX seconds. Pass milliseconds as the
current time.

- Keep one `UsageReadings` per workspace. Load `UsageReadings::from_cache(saved,
  &known_connections)` and store `cache(&known_connections)` on the device
  under `usage_cache_key(scope)`. Remove the key on `None`. A Viewer can use
  the verified Relay preference store. Only complete readings for known
  connections survive. A restored reading is marked `kept` pending a new poll.
  Save `ShownLimits::cache()` under `SHOWN_LIMITS_KEY` for picker column widths.
- Capture `readings.revision(id).cloned()` before polling the selected account.
  Apply `insert_if_current(&settings, snapshot, revision.as_ref())` only in the
  same workspace. Preserve earlier readings after failures. For live events
  call `update_from(value, now, |connection, provider| ...)` with a check of the
  provider and owning execution host. Reset sign-in status on account changes.
- Use `get(&settings)` for the selected model, `visible_limits` for the composer
  and picker, `account_limits` for Connections and `ShownLimits::expected` while
  checking. Set the renewing flag for `quota_pace` while a fresh reading is
  pending. `PoolHold` keeps each card from mixing rounds as accounts answer.
  If a connection keeps its id but changes login, also call
  `PoolHold::forget_connection` on each group. A pending peer must never
  keep the previous account's contribution visible after revocation.
- `balance_groups` keeps WSL separate. For an unpinned new chat, gather eligible
  connections in picker order and apply `excluded_connections`. Supply
  `account_activity` to `balance_candidates`, then `balanced_account` with the
  current choice for settled ties. Exclude deselected connections from the
  overall bar. Preserve manual selections, existing chats, restored drafts
  and explicit connections. `workflow_candidates` supplies the 1.x fallback
  when every account on a workflow's target is excluded.
- Use `measured_context` and `context_pace` for normal updates. Run the optional
  replay byte count in `context_for` outside the typing path. The GPUI controller
  caches only the current context figures and forecast. It tracks navigation,
  hydration, model capacity and the provider's reading. During a reply,
  `Store::context_revision` advances on accepted token and compaction events.
  Text and tool updates can be saved without recomputing the same figures.
  The cache never retains a lease on a chat or message. A visible prompt-cache clock
  owns one expiry timer. Closing the panel drops it. `credit_reading`
  shows account balances and the configured Codex estimate.
- Only the native executor calls `plan_continue` on a limit error. Check
  `drives_continue`, exclude workflow chats and persist changed plans.
  The desktop and service use `scheduled_step` around the 1.x `continue_step`
  rules. A kept reading or sparse event cannot by itself confirm capacity.
  Retire the old `ResetTarget` when the next login, model, environment,
  archive state or decision changes. A delayed answer for A cannot drive
  an A → B → A switch or a controller after disconnection. A fresh reply
  uses a new check ticket. Coalesce reads of the
  exact account, then check workspace, reply and connection before retrying
  with `read = true`. Call `apply_plan` for `Plan`. For `Send`, apply the ordinary
  send gates and use `CONTINUE_TEXT` with `sentBy = "limit"`. Call `hold_continue`
  on history or snooze and `cancel_continue` on dismissal. A Viewer can display,
  hold or cancel a plan. It never owns the timer. The shared
  `Chat::append_user` consumes a pending plan only after accepting a
  user message. This preserves the previous alert and recorded usage.
  Rewind and undo cannot schedule a duplicate continuation.
- `chat_spend`, `reply_tokens`, `claude_costs` and `account_changes` distinguish
  reported per-reply charges, older cumulative estimates and account-wide
  observations. See `src/spend.rs`, `src/claude.rs` and `../../docs/USAGE.md`.

## Account controls

Connections displays full account windows, reset times and budgets, balances,
and when the last reading arrived. Usage displays the active account. Both
show Claude's live limit status or Codex's plan and optional workspace notices.
Notice bodies are plain text. Switching accounts or losing the owning computer
closes any pending confirmation and drops notices for that view.

An eligible Codex account reports a positive reset-credit count and at least
90% usage of the main five-hour or weekly window. An auxiliary model limit
cannot enable a reset. The selected account's host checks eligibility again
in the CLI process that will deliver a confirmed request. An unknown outcome
retains that request's idempotency key in the originating client's memory.
Closing either panel preserves the attempt. A retry asks for confirmation
again. A changed login, host or lender cannot reuse the old authorization.
A conclusive outcome refreshes that account's limits. Neither sign-in nor
automatic continuation spends a reset credit.

After a debug Windows build, run these checks from `desktop-gpui`.

```powershell
node qa/workspace-native.mjs --debug --account-credits --native-only
node qa/workspace-native.mjs --debug --reports --native-only
node qa/workspace-native.mjs --debug --receipts --native-only
node qa/workspace-native.mjs --debug --compaction --native-only
node qa/workspace-native.mjs --debug --usage --delayed-meter --native-only
node qa/workspace-native.mjs --debug --limit-switch
node qa/workspace-native.mjs --debug --limits
```

For paired desktop, Chromium and WebKit coverage run `node web/build.mjs`
and repeat the first five commands without `--native-only`. Run
`node qa/workspace-native.mjs --debug --paired-limits` for cross-device
cancellation and rewind. The last two commands in the block above
exercise only the local executor. Use disposable data only.

`--usage --delayed-meter` holds a secondary account response until the
agent picker is on screen with keyboard focus on that row. One window
returns. The row stays in place and Enter selects the highlighted account.
The paired tests read the numeric description for each row in the
accessibility tree. Losing and restoring the secondary account affects
only its own limits.

To exercise an in-place login replacement separately, run this from
`desktop-gpui` after a debug build.

```powershell
node qa/workspace-native.mjs --debug --account-credits --aggregate-ownership --native-only
```

A second account deliberately withholds its reading. The first changes login
while Connections is open. Its old 91% and 19% readings must disappear before
the second account replies. The settled pool then contains only the new 95%
five-hour window and the average of two weekly windows (24% and 18%). This
scenario exercises no redemption control.

`--limits` checks a new user message, explicit and automatic continuations,
rewinding back to an earlier limit and restarting after the reset deadline.
All dates shifted for this test belong to the disposable profile. Its
separate phone test sends the replacement, rewinds and restores it, then
checks the executor's saved message each time. The service regression
`a_rewound_user_continuation_rejects_a_pending_reset_check_on_the_executor`
checks an answer arriving after the original reply ID reappears. Run it from
`desktop-gpui` with this command.

```powershell
cargo test --manifest-path service/Cargo.toml --lib a_rewound_user_continuation
```

Run `--account-credits` to check reset controls. This creates
its own managed test profile and a loopback relay. Its synthetic Codex
executable reports workspace notices, an hourly budget near reset and a daily
weekly quota guide. The five-hour and weekly readings rise from 91 to 95%
and 19 to 24% respectively. The saved before and after observations, exact
session token and credit amounts, and separate 4% and 5% estimates belong
to that conversation. The desktop driver
changes the account during confirmation. The desktop and both emulated
mobile engines cancel one confirmation, drop the first confirmed reply,
retry across panels with the same key, and verify a refreshed reading.
Stale-turn and child-thread token notifications arrive after the valid
parent data. The saved token counts and per-reply credits must still belong
to that parent. Forced quota exhaustion replaces the budget with guidance.
A subsequent failure keeps the last readings visible and a retry updates
them without spending another credit.
These checks cannot establish real enterprise notice availability or actual
billing outcomes.

The `--reports` journey opens Usage for two archived conversations. A Claude
account-wide credit observation should leave the missing token totals and cost
unreported. A Codex conversation should show the session's token totals,
six-decimal dollar and credit amounts, and the weekly quota attributed to the
chat. Per-window estimates match by account and reset. They cannot extend past
the used portion of a meter. Closing the panel clears the selected reading.

The `--receipts` journey validates three isolated histories against the 1.x
workspace schema before opening them. It covers the 60,000 input tokens
added by a Codex reply, separate cached and reasoning counts, a rewind,
a $0.70 continued Claude reply inside a $1.50 total and the exclusion of
an older cumulative cost where individual charges are unknown. The measured
context shows the remaining room and estimated exchanges to compaction.
Both progress bars in the composer and detail cards expose their numeric
readings, period guide, chat share and stale state to assistive technology.

`--compaction` uses an independent loopback replica to move the cache clock
of one synthetic Claude turn. It checks local time, the five-minute lifetime
and automatic expiry without adjusting the system clock. `--idle-compact`
exercises the independent one-hour schedule on Windows.

`--limit-switch` waits for a real application request on account A, changes
the next reply to B and back to A, then releases the earlier requests. The
new reading must postpone the turn when it reports an exhausted window.
A separate delayed response after cancellation cannot revive the plan.
Only the marked synthetic CLI understands the test gates. No production
billing endpoint, account or quota is involved.

## Background API

Create one `ReportWorker::new()` per open workspace. It returns a cloneable sender
and an `async_channel::Receiver<ReportEvent>`. Use `.send(ReportAction)` from
the controller and a single asynchronous receiver task. Requests are ordered.
Keep the latest caller-generated request ID for each view. Ignore stale results
and propagate `Error { id, message }` to the affected view.

| Request | Inputs and result |
| --- | --- |
| `Sync` | Supply `id`, `changed: Vec<Arc<Chat>>`, current `order: Vec<String>`, `fleet: Arc<Fleet>`, account-only `live: Vec<UsageSnapshot>` and `now_ms: u64`. Start with all relevant chats. Then send only new or revised chats, including freshly hydrated history. IDs omitted from order are removed. Apply **every** returned `Limits { changes, .. }` with `changes.apply(&mut estimate)` in order. |
| `Cost` | Supply `id`, `choices: CostChoices`, `colors: HashMap<String,String>` keyed by account ID, and `plot_width: usize` in CSS pixels. `Cost { report, .. }` returns a boxed `CostReport` for the last Sync clock. Request again when the selection, plot width or account palette changes. |
| `Time` | Supply `id`, `chat: Arc<Chat>` and `reply_id: Option<String>`. `Time { report, .. }` returns a boxed `TimeReport`. A single response includes the preceding user's question. An absent or outdated ID resolves to the whole chat. |
| `Spend` | Supply `id` and `chat: Arc<Chat>` for the selected conversation. `Spend { id, spend }` returns session costs and token and credit totals. Bind the result to the same chat snapshot and discard it on replacement or dismissal. |
| `Inspect` | Supply `id`, `chat: Arc<Chat>` and one `reply_id`. `Receipt { id, receipt }` returns that reply's time breakdown, own token counts and charges. Read `account_changes` from the same saved message separately. |
| `Clear` | Invalidates outstanding work and clears the worker's records. Reset local estimates, pending IDs and visible data at the same boundary. Discard queued events from the old session. Start the next session with a full Sync. Dropping the last sender closes the worker. |

Native uses a dedicated thread. The Viewer sends compact records to a separate
module Worker. Batches yield to the browser, old message identities stay local
and time rows and limit changes return in pages. The initial exchange omits
user text, responses, tool histories, attachment bodies, profile paths and
instructions. Only a Time request includes first-line labels and the tool
metadata it needs. An internal transfer batch never limits report size.
When a browser worker fails to load or a transport error occurs, replace the
worker and send a full Sync.

## Rendering

`CostChoices::default()` selects estimated cost for seven days. Keep choices in
window memory. `CostReport` includes effective filters, tiles, periods, ranked
rows, keyed series, columns, hour and weekday cells, and the uncounted-reply
summary. Resolve `CostLegend.token` through theme tokens. Mix its `tint`
percentage in Oklab with the remainder from `surface-1`. Account and model colors
stay stable across filtering. Text uses foreground tokens. Keep labels available
through touch, pointer and keyboard. Hours use the reader's local calendar.
`DateLabels` uses browser Intl or Windows ICU. Other native targets currently
have English and Portuguese fallback formats.

`TimeReport` separates measured families and unrecorded time. Its timeline and
span tracks appear only for a single timed response. Keep plan steps in order
and sort notes by duration. Child tools can overlap. Their union contributes
to the corresponding agent's breakdown, never to the wall-clock total twice.
`time_report_markdown(report, title, scope, None)` copies all displayed data.
Use `Some(20)` for the 1.x summary with omitted counts. `tool_visual`,
`command_kind`, `file_type_icon` and `relative_file_path` share the 1.x work
history conventions.

## Build and verification

The parent PWA build imports `buildUsage` from `../usage/assets.mjs` and
adds `...buildUsage(out, bindgen)` to its offline files before hashing them.
The generated module worker loads only `usage.js` and `usage_bg.wasm` beside it.
It does not require shared memory or cross-origin isolation.

Run from `desktop-gpui/usage` with Node 24 and the matching wasm-bindgen CLI.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown --all-targets -- -D warnings
cargo test --locked
node tests/browser.mjs --release
```

The native differential tests load real 1.x TypeScript through a test-only
Node resolver. Synthetic data covers account changes, clocks and DST, limit
attribution and fitted weights, account balancing, recovery and continuation,
provider estimates, cost charts, overlapping tasks, Markdown and time reports.
The worker scenario uses 303 replies plus a fork, an edited charge, a deletion,
identity reuse, a paged timeline, a scope change and sign-out. The browser
checks run actual WASM Workers on loopback with Playwright mobile Chromium and
WebKit emulation. They do not verify live provider bills, a physical device,
the GPUI charts or a production deployment.

## Usage parity evidence

The table records a Windows verification pass and paired Playwright Chromium
and WebKit mobile emulation on 19 December 2026. `product-*` names identify
local screenshots and geometry logs. Each journey builds a disposable profile.
Both viewers connect to a private loopback instance of the 1.x protocol.
The synthetic processes speak provider protocols. Billing, sign-in and quota
changes are controlled by those processes.

The reference column names 1.x modules under `src/lib` and `src/lib/components`.
The shared implementations are in this crate's `src` and the comparisons against
the TypeScript implementation are in `tests`. UI hooks live under
`../src/workspace/usage`, `../src/workspace/compaction`,
`../src/workspace/messages.rs` and `../src/composition/header`.

| Feature | Reference | Rust and verification | What the check established |
| --- | --- | --- | --- |
| G01 | `usage`, `live-usage`, `usage-cache`, `shown-limits`, `compaction` | `context.rs`, `readings.rs`, `cache.rs`, `windows.rs`, GPUI `measurement.rs`, domain `compaction.rs` | `--usage --delayed-meter` product-MJxuiz verified focus and selection through late responses, an omitted window, account login loss, event and device-only reload. `--compaction` product-zP6UTy checked the local clock, five-minute cache description, automatic expiration, drafts, custom sizes and applied CLI settings. `--idle-compact` product-vK4fY7 verified the separate one-hour idle plan on Windows. |
| G02 | `pace`, `QuotaBars`, `UsagePanel`, `CreditUsage`, `AccountControls` | `pace.rs`, `account.rs`, `balance.rs`, GPUI `view/gauge.rs` and `credit.rs` | `--account-credits` product-awW9U6 checked compact and expanded shares, daily pace bands, hourly and daily budgets, reset timing, exhaustion, stale values, recovery, notices as text, identity changes and retry after a lost response. The fake process accepted one synthetic redemption. |
| G03 | `account-balance`, `PoolUsage`, `NewChatSettings` | `balance.rs`, `pool.rs`, `tests/scratches.rs`, GPUI `balancing.rs` | `--balance` product-aOu688 verified pool averages, per-computer exclusions, selection, a pinned account and occupied drafts. Numeric comparisons cover ties, reset priority and incomplete polling rounds. Windows `--account-credits --aggregate-ownership --native-only` product-5QJ6UF removed the revoked login's held average during a delayed peer check and showed the new 95% and 21% averages. |
| G04 | `usage-limits`, `auto-continue`, `limit-resets` | `resets.rs`, `continuation.rs`, `continuation/target.rs`, domain `limits.rs`, service `maintenance.rs` | Windows `--limits` product-43IsCQ and `--limit-switch` product-tekuvE exercised snooze, held reminders, cancellation, automatic and manual continuation, late A → B → A replies and durable retry decisions. Rewind after a user message and a restart past the deadline preserved the original alert without scheduling another turn. `--paired-limits` product-czw58g verified remote cancellation, archive, replacement, rewind and undo on both phones in emulation. |
| G05 | `spend`, `claude-costs`, `ChatSpend`, `ReplyFooter` | `spend.rs`, `claude.rs`, `replies.rs` | `--receipts` product-Zncxn0 distinguished a 60K delta from 100K cumulative tokens, a 30K own turn after rewind, $0.70 from a resumed Claude session and incomplete older receipts. `--account-credits` ignored late token usage from another turn and a child thread. `--reports` product-4HIVGB checked per-chat allocations and credit precision. |
| G06 | `limit-use`, `limit-thread`, `limit-replies` | `limits/`, `worker/`, `tests/limits.rs`, `tests/worker.rs` and `tests/browser.mjs` | Worker checks verified incremental edits, deletions, forks, period rates and attribution. Chromium and WebKit each processed 303 replies in a dedicated WebAssembly worker. `--receipts` checked the 4% and 6% estimates in the expanded reply and footer. `--account-credits` verified an observed 4% and 5% during the corresponding active windows. |

Run each option with `node qa/workspace-native.mjs --debug` from
`desktop-gpui` after building both clients. For the full desktop appearance
scenario use `--appearance-product --native-only`. Windows product-AzT5Xm
also covered the short view at 300% zoom. Standalone worker tests run from
this crate as described above.

A subsequent Windows run, product-Ty2XeB, reached the exhausted state but
timed out checking the failed refresh. The recorded Refresh button moved
below the visible panel, and the next frame had closed the panel. That
repeat did not verify the failure or recovery steps. Product-awW9U6 above
completed the journey on Windows and both emulated engines.

These checks establish the behavior of the app for the supplied protocol data.
They cannot verify a real provider's resumed-session costs, measured charges,
quota reset or share, enterprise notices, use of a paid credit, or interaction
on a physical iPhone.
Real monetary actions are outside this test plan.
