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
- `balance_groups` keeps WSL separate. For an unpinned new chat, gather eligible
  connections in picker order and apply `excluded_connections`. Supply
  `account_activity` to `balance_candidates`, then `balanced_account` with the
  current choice for settled ties. Exclude deselected connections from the
  overall bar. Preserve manual selections, existing chats, restored drafts
  and explicit connections. `workflow_candidates` supplies the 1.x fallback
  when every account on a workflow's target is excluded.
- Use `measured_context` and `context_pace` for normal updates. Run the optional
  replay byte count in `context_for` outside the typing path. `credit_reading`
  shows account balances and the configured Codex estimate.
- Only the native executor calls `plan_continue` on a limit error. Check
  `drives_continue`, exclude workflow chats and persist changed plans.
  `continue_step` returns `Wait`, `Read`, `Plan` or `Send`. Coalesce reads of the
  exact account, then check workspace, reply and connection before retrying
  with `read = true`. Call `apply_plan` for `Plan`. For `Send`, apply the ordinary
  send gates and use `CONTINUE_TEXT` with `sentBy = "limit"`. Call `hold_continue`
  on history or snooze and `cancel_continue` on dismissal. A Viewer can display,
  hold or cancel a plan. It never owns the timer.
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
```

For paired desktop, Chromium and WebKit coverage run `node web/build.mjs`
and repeat both commands without `--native-only`. Use disposable data only.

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
These checks cannot establish real enterprise notice availability or actual
billing outcomes.

The `--reports` journey opens Usage for two archived conversations. A Claude
account-wide credit observation should leave the missing token totals and cost
unreported. A Codex conversation should show the session's token totals,
six-decimal dollar and credit amounts, and the weekly quota attributed to the
chat. Per-window estimates match by account and reset. They cannot extend past
the used portion of a meter. Closing the panel clears the selected reading.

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
| `Inspect` | Supply `id`, `chat: Arc<Chat>` and one `reply_id`. `Receipt { id, receipt }` returns that reply's charges and account observations separately. |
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
