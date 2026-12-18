# Shared usage decisions

`studio-usage = { path = "usage" }` works on desktop and WebAssembly without feature flags. The crate receives account and conversation data from the controller. It has no credential, provider, network, persistence or UI access. The only platform-dependent input is the current time zone for provider notices and clock labels. Supply timestamps in milliseconds at public call sites. Provider readings retain the 1.x Unix-second fields.

## Controller integration

- Keep one `UsageReadings` per open workspace. Start with `UsageReadings::from_cache(saved, &known_connections)`. The `cache(&known_connections)` result is 1.x JSON, or `None` to remove the key. Use `usage_cache_key(scope)` and store the result on the device. A Viewer can use its verified Relay preference store. Only complete readings for known connections survive. A restored reading is marked `kept` and receives a fresh poll. Store `ShownLimits::cache()` under `SHOWN_LIMITS_KEY` for picker column widths.
- Check the workspace and exact account before polling. Capture `readings.revision(id).cloned()` at request time and call `insert_if_current(&settings, snapshot, revision.as_ref())` only in the same workspace. Preserve earlier readings after failures. For live events call `update_from(value, now, |connection, provider| ...)` with a check of the provider and owning execution host against the fleet. Reset the controller's sign-in status when an accepted update changes the account. Do not accept account revisions from retired sessions.
- Read the selected model through `get(&settings)`. Use `visible_limits` for the composer and picker and `account_limits` for Connections. Pass the last known slot list from `ShownLimits::expected` while checking. `quota_pace` uses the actual measurement instant and daily shares for windows over one day. Set the renewing flag while a fresh reading is pending. Use `PoolHold` per card to avoid showing mixed rounds as the accounts answer. Group by environment. Exclude deselected connections from both selection and the overall bar.
- `balance_groups` keeps WSL separate. For a new unpinned chat, gather eligible connections in picker order and apply `excluded_connections`. Pass `account_activity` into `balance_candidates`, then use `balanced_account` with the current choice only for settled ties. Manual choices, existing chats, restored drafts and explicit connections remain pinned. `workflow_candidates` adds the 1.x fallback when every account on a workflow's target is excluded.
- `measured_context` reads provider context without serializing history. Use it with `context_pace` for the normal meter. The optional `context_for` forecast walks the domain's replay entries through a byte counter. Keep this off the typing path. `credit_reading` shows separate account balances and the configured Codex estimate. It never consumes credits or attributes expenses to a reply.
- On a limit error, only the native executor calls `plan_continue` on the current reply. Restrict further work with `drives_continue`, exclude workflow chats and persist changed plans. `continue_step` returns `Wait`, `Read`, `Plan` or `Send`. For `Read`, refresh the exact account and then recheck workspace, reply and connection before stepping with `read = true`. The controller coalesces concurrent requests. Apply `Plan` through `apply_plan`. A held or cancelled plan survives late responses. For `Send`, enforce the ordinary send gates and use `CONTINUE_TEXT` with `sentBy = "limit"`. A user move to history or snooze calls `hold_continue`. Dismissal calls `cancel_continue`. A Viewer may show, hold or cancel a plan but never owns the timer.

## Evidence

Run in this directory after installing the root Node dependencies. The original TypeScript modules run in Node 24 against synthetic inputs only. They use an in-memory cache and no account action.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown --all-targets -- -D warnings
cargo test --locked
```

The native suite compares the original 1.x implementation for model-specific windows, sparse updates, stored readings, daily and hourly quota calculations, account ranking and pooled usage, credit formatting, reset zones and daylight-saving transitions, continuation plans, compaction and context growth. It also tests invalid hosts, expired events and stale replies. The WebAssembly check compiles these shared decisions. Real browser clocks, the GPUI controls, a physical iPhone and live accounts require separate integration verification. Time labels use the device zone with a 24-hour clock and English day names.
