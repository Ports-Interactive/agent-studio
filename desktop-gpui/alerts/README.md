# Agent Studio alerts

`studio-alerts` has no GPUI dependency. Both window types consume the same conversations from `studio-domain`. The optional `relay` feature is on by default. Workflow code that only needs `requests_attention(&Message)` can turn off default features.

## Window ownership

Create `Tracker::new(now_ms)` once per workspace session and use `observe(store.chats(), &signals, now_ms)` after loading, reconciling a checkpoint, changing a reply's lifecycle, receiving Monitor reports, switching the visible chat or changing focus. The first observation quietly records known history. The result contains the sidebar's pending count, desktop notifications and the next absolute wake time for a provisional question or a known usage reset. Never poll on every render. Reset the tracker on workspace replacement.

- Set `Signals::open` to the displayed chat and `foreground` only for a focused, visible chat window. Pass comparison groups, hidden workflow chat IDs, chats held by Monitors, chats awaiting their Monitor check, and run statuses in `Signals`. Mute native delivery on servers and in browsers. Suppressed notices are consumed.
- `unseen` and `mark_read` are per-window. Reading a dot leaves the pending badge count intact. A comparison grid reads its member rows together. Opening the lead alone leaves the others in the background. Hidden workflow workers stay quiet. An authoring assistant may still ask a direct question.
- Use `Completion::incoming` before accepting an incoming chat. After merging, verify the message and run are still current. Tell `MonitorWatch::completes` about a new remote completion, including one that arrived as a live event. The desktop skips replies owned here. The watch waits for a heartbeat from the owner and releases the check on failure, a replacement run, deletion or the 15-second deadline. A confirmed Monitor stays active for up to five minutes after its last report, in relay time.
- Pass full heartbeat results to `MonitorWatch::hear`, including offline peers. Combine the earliest `next` time with the tracker's next wakeup. `unheard` clears provisional waits, retaining the last reports through temporary outages. `forget` discards the departing workspace's reports. When a connection recovers, renew the active lease so any read receipts can be picked up immediately.
- Queue native activations via `Target::native` or a browser `Event::Open`. `Router::follow` waits for the authenticated store, the destination and an in-progress draft image read. Comparisons open their lead. Clear the queue on disconnect and clear the URL hash after following the target.
- `View::observe` emits a revisioned foreground lease on changes and every five seconds. Force a refresh on blur, hide, connection or sync. Pass no chat for a server. Send `Lease::publish` through the current relay or `Browser::publish` on the PWA. Failed alerts never hold up a conversation save.

## Desktop

Construct `Desktop::new(true)` only for an explicit native profile with system integration. `Desktop::default()` and isolated modes must stay inactive. Dispatch returned `HostRequest` values through `studio-host` on the worker. Forward `badge` changes to the platform overlay worker. Settings, sounds, test notices, workflow notices and chat delivery use the existing command and receipt formats.

Keep `watch::Watch` in the same controller. Call `start` only on a native desktop with initialized storage. `toggle`, `cancel`, `shut_down_now` and `tick(now_ms)` produce effects. Schedule `next_wake` as absolute wall-clock milliseconds. Pass each host ticket to `request(&ticket, &desktop)` once. Reply through `finish` with the host result, current time, focus and a closure that counts local work from the host's current runs, replies starting here, local queues, continuations and workflows. The helper `unfinished_chats` deduplicates chat IDs. Return `None` if the work registry is unavailable.

A `Prepare` ticket requires saving drafts and conversations and publishing them before reporting success. Any error disarms the watch. A fresh host check follows a successful save, and the service checks for new replies before and after releasing parked CLIs. Desktop notifications use `Notify` and errors use `Failed`. A disabled desktop cannot produce an executable command. The host also rejects shutdown and external alerts for both test profile types.

## Browser

`node desktop-gpui/web/build.mjs` builds a local preview with no push worker. `node desktop-gpui/web/build.mjs --release` includes the production subscription bridge and worker. `STUDIO_GPUI_PUSH=0` or `1` explicitly overrides the build selection. Push also requires secure HTTPS, a non-loopback, non-test page, application opt-in through `Browser::new(true)`, browser support and a paired workspace. No registration from a sibling Viewer or an ancestor scope is used. Serve at a directory such as `/gpui/` with the paired API at `/v1/`.

Retain the token from `Browser::listen`. A dropped listener removes its callbacks. `Event::Foreground` updates the view lease and `Event::Open` enters the router. Reapply `badge` after a checkpoint because a background notification can change the displayed count. In the notification settings panel check `supported` and `permission`, refresh while visible on return and every `REFRESH_MS`, and skip refresh while `busy`. Call `push(&relay, Action::Enable)` directly in the button handler **before** spawning the returned future. Safari needs the gesture for permission. Use `Action::Disable` to revoke on the relay before unsubscribing, and `Action::Test` only on the user's request. Drop settings and retire the relay on workspace change. Never log subscription objects.

When the permission is blocked, the control stays disabled until the permission changes in device settings. A refresh on focus or visibility change picks up the new permission. Revocation takes effect when the relay acknowledges the DELETE. If browser cleanup fails, keep the device off and show the returned warning. A browser that opts in again can reuse a still-valid subscription.

The shell cache holds only the named public files of the build. It checks the digest of each asset, rejects redirects and private responses, and discards failed updates. A scope's old caches can be cleaned without touching Svelte, another GPUI install or its optional fonts. Navigation to a chat carries its identifier in a fragment. The worker focuses a matching app window without navigating away from its draft.

## Verification

From the repository root, with dependencies installed and the GPUI web build's wasm-bindgen available, run the following. `GPUI_BINDGEN` may point to the same compiler elsewhere.

```powershell
cargo test --locked --manifest-path desktop-gpui/alerts/Cargo.toml
cargo clippy --locked --manifest-path desktop-gpui/alerts/Cargo.toml --all-targets -- -D warnings
cargo clippy --locked --manifest-path desktop-gpui/alerts/Cargo.toml --target wasm32-unknown-unknown --all-targets -- -D warnings
cargo check --locked --manifest-path desktop-gpui/alerts/Cargo.toml --no-default-features
npx --no-install tsc -p desktop-gpui/alerts/tsconfig.json
node desktop-gpui/alerts/tests/worker.mjs
node desktop-gpui/alerts/browser-check.mjs
node desktop-gpui/surfaces/browser-check.mjs
node desktop-gpui/qa/notification-permissions.mjs
node desktop-gpui/qa/workspace-native.mjs --alerts
node desktop-gpui/qa/workspace-native.mjs --alerts --coordination
node desktop-gpui/qa/workspace-native.mjs --monitors
node desktop-gpui/qa/workspace-native.mjs --paired-limits
```

The native tests and both browser drivers check the same 168 synthetic transitions against the 1.x desktop alert, unread and pending reducers. Node runs the TypeScript reference from `tests/legacy/traces.mjs`. Cases include progress, questions before their text arrives, error and cancellation banners, comparison groups, workflow roles, remote Monitors and quota resets. Install the root Node dependencies before running them.

The Rust cases exercise pure state with synthetic data. No host, power command, chime or OS notification executes. The worker tests use a JavaScript VM and synthetic registration. The browser checks compile the Rust adapter to Wasm and run in fresh Chromium and mobile WebKit contexts. A real loopback worker installs and reloads offline after the local server closes. A second context uses intercepted HTTPS, synthetic permission and PushManager objects, and simulated relay replies. It checks stale session retirement, key rotation, expired subscriptions, request order, badge serialization, click routing and read receipts. No push service or external destination is contacted.

The paired browser case also checks that delayed worker lookups cannot clear a newer local notice after a tab loses foreground ownership. The case connects two independent Wasm clients to a real 1.x relay in a temporary directory. The HTTPS test origin is intercepted in memory. Its only outbound transport is a fixed loopback connection. A local push sender checks urgency and captures the synthetic notices. The case covers the hold interval, lease expiry, stale reads on a second device, temporary and permanent delivery failures, retries, session rotation, seven-day expiry, re-enabling and delayed registration. A native bearer request to manage a browser subscription must fail.

On Windows, Playwright intercepts WebKit requests before their HttpOnly cookie is attached. This proxy uses only the fresh context’s cookie for the requested API path, after checking the origin, path and Secure and HttpOnly flags. It checks SameSite=Strict on the real response header because this WebKit build reports the cookie as SameSite=None. The separate loopback tests exercise the browser’s network layer directly.

The app-level journey needs a freshly built GPUI web bundle. It composes the release notification bridge with the same app entry point, serves it inside the intercepted origin and drives the regular GPUI settings. It checks disabled and pending controls, opt-in, test, revocation, failed cleanup, re-enablement, an unsent draft, opening another chat via the worker, expired login and badge clearing. It does not expose test controls on the release path. Permissions, registration, badges, vendor delivery and the system notification UI are simulated.

The Windows journeys need fresh GPUI release binaries for desktop and web. `--alerts` asks and answers a question through an isolated Codex fixture and the local relay. `--monitors` runs a synthetic Claude native workflow through Monitor expiry and its report. `--alerts --coordination` pairs a desktop on a private Windows desktop with two simultaneous phone viewers, Chromium and WebKit, using the same guarded release bridge as the permission test. Real GPUI windows publish three independent foreground leases. A reversed lease must not hide the next reply. Two simulated phone deliveries are withdrawn when the desktop reads the reply, including on a viewer that goes offline before the read and comes back. The case checks that a newer alert survives, a read during the hold suppresses delivery, restarting a monitored host ends its hold, and all three pending counts agree. A fifth chat reaches its quota reset with automatic continuation off. All three counts and the desktop’s unread dot must update without a change to the relay revision. Delivery timing uses a disposable relay clock. The clients use their regular clocks.

Playwright’s built-in service worker blocker on Chromium throws a SecurityError when it reads navigator.serviceWorker in a sandboxed iframe, even with an otherwise empty document. The isolated app case rejects real registration calls on the browser prototype and requires the synthetic registration and permission objects before starting the app. Every route is intercepted. The independent driver cases still use Playwright’s built-in blocker.

For an offline shell test, match `web/serve.mjs` and serve static resources with `Cache-Control: no-cache`. A fixture that marks every public asset `no-store` makes the installer reject the entire candidate. A test awaiting `navigator.serviceWorker.ready` then waits forever because that promise never rejects. The surface check looks for an activated worker controlling the page. The shell checks separately reject `private`, `no-store` and their combination, including when hashes match.

Windows Playwright WebKit can return “WebKit encountered an internal error” on navigation with its network-emulation switch, before the worker receives a fetch. Closing the disposable listener tests offline startup in both engines. That WebKit build also attached a synthetic root cookie to an independent fetch with `credentials: 'omit'`, even without request interception. The checks compare this control and prove the relay's `Path=/v1` cookie reaches only the simulated API. No private response or failed update entered the shell cache. Physical iPhone behavior, real delivery, OS notifications and actual shutdown remain unverified.
