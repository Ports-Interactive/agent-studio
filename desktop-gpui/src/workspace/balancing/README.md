# Account balancing

G03 follows the 1.x `+page.svelte` effects for blank scratch conversations, `NewChatSettings.svelte`, `PoolUsage.svelte`, `account-balance.ts` and its browser spec. Algorithms and per-scratch selection state live in `studio_usage`. GPUI drives them only on a change to the visible scratch, connection set or usage. The account choice keeps the selected computer, provider, model and reasoning. A choice by usage changes only the draft. It never writes a new preferred account. Explicit choices stop following usage. Text and attachments protect an established choice, and mentions protect a draft even before a choice settles.

## Workspace hooks

- Declare `mod balancing`, initialize `Workspace.balance: balancing::Balance` with `Default`. Use the composer helpers `computer_id`, `environment_online`, `agent_picker_open(cx)` and `has_composer_mentions(cx)`, plus `Native.server` from the installation and `appearance::account_color`.
- In `activate_selection` call `ws.activate_balance()` immediately after `ws.select_default()`. In `new_chat` call `ws.pin_balance()` after activation when an account was explicitly requested, and do so in `update_settings` for explicit account picks only. Folder and computer changes stay automatic. In Agent picker title or tooltip use `ws.account_chosen_by_usage()` after the existing chat-specific cases.
- At the start of `render_workspace`, call `self.balance_accounts(w,cx)`. This compares a small stamp and coalesces the actual choice outside rendering. On return to a visible chat call `self.refresh_balance(w,cx)`. When generating the opt-in QA report only, attach `report["balance"] = self.balance_probe(cx)`.
- Make `Usage.shown`, `Workspace::checking` and `Workspace::usage_error` visible to `workspace`. On visible Settings refresh, extend the usual usage targets with `ws.settings_balance_targets()`. Use the existing visible-page minute timer. No extra background timer is needed.
- Invalidate with `ws.balance.changed()` when account status or fleet changes, on changed relay presence or account updates, when restoring or pruning cached usage, in `keep_reading`, and as soon as each usage poll is removed from the pending map, even on errors. Repeated unchanged heartbeats do not invalidate.
- Add `self.balance_settings(width,cx)` to Settings after notifications. In Connections insert `self.overall_usage(provider,&[&env.id],width)` using `.children` between the CLI path and account rows. Overall usage honors per-computer exclusions even when automatic picks are off.

## Isolated verification

`cargo test --manifest-path desktop-gpui/usage/Cargo.toml --locked --test balance --test scratches` includes direct comparisons with the original TypeScript and Svelte selection effects. `cargo test --manifest-path desktop-gpui/Cargo.toml --bin studio-gpui balancing` checks save rollback, field preservation, legacy exclusions and stale actions.

Use a fresh QA profile only. In the fixture CLI at `host/tests/support/codex.rs` include `#[path = "../../../src/workspace/balancing/qa/peer.rs"] mod balance_peer;` and at the start of `limits()` return the optional value from `balance_peer::limits()`. It is inactive outside the marked synthetic CLI and profile. Build the test CLI again. The standalone files in `qa/` never link into the app.

1. Call `const fixture=stageBalance(profile)` from `qa/journey.mjs` after preparing the new empty v4 profile and before launching GPUI. The fixture returns two isolated account IDs with different limits.
2. Adapt the native driver from `qa/workspace-native.mjs` with `runBalance({fixture,press,until:async(...args)=>{await until(...args);return frame.state},state:()=>frame.state,shot,saved,type,input})`.
3. For a viewer run, pair that staged desktop to a new loopback-only `pwaFixture()`. After login use `runBalance({fixture,press:button,until,state,shot:screen,saved:desktop.saved,type,page})` in `qa/workspace-web.mjs`. Run Chromium and WebKit separately. The test checks persisted local changes and protects the desktop defaults.
4. On another fresh staged fixture call `renderReference({build,profile,out})` from `qa/reference.mjs` with the unmodified 1.x build. Its original desktop transport mock receives the same two readings. It refuses requests outside the temporary loopback origin.

The product journey exercises combined limits, account exclusions, save and rollback, preserving explicit choices, following usage only on eligible new drafts, protecting nonempty drafts, Connections Chat and reload on a paired viewer. If a previous viewer left a draft, the next device must retain its text and chosen account on reload. The exclusions and master switch remain local to each verified installation.

These tests exercise synthetic usage. They cannot attest to live account quotas or to a physical phone.
