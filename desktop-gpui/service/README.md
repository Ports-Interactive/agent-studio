# Unattended computer

The native desktop and the separate `studio-service` executable start the same service controller. The separate executable has no GPUI, tray, foreground chat, sign-in window or desktop installer. Its host uses the same provider adapters and isolated account profiles as the desktop. The Linux native build requires a Rust toolchain, pkg-config and the ALSA development library for the inherited host dependency. No display server is needed to run chats.

## Build and check

Install the repository's locked npm dependencies using `npm ci` at the repository root. Node bundles the shared three.js viewer during compilation. The resulting native binary runs without Node. Run these commands from `desktop-gpui`.

```bash
cargo build --locked --release --manifest-path service/Cargo.toml
service/target/release/studio-service --server-check
```

The probe returns `agent-studio-server 1` and exits before accessing a profile or connecting to a workspace. The standalone executable without service mode exits with code 2. The desktop without service mode follows its normal startup path.

## Service environment

- Set `AGENT_STUDIO_SERVER=1` only for this process.
- `AGENT_STUDIO_RELAY_URL` is the HTTPS origin. HTTP is accepted only on loopback.
- A service manager can supply the file `relay-key` under `CREDENTIALS_DIRECTORY`, for example using systemd LoadCredential. An explicit `AGENT_STUDIO_RELAY_KEY_FILE` takes precedence. The key stays out of arguments and environment variables. On reconnect the host reads the file again.
- `AGENT_STUDIO_COMPUTER_NAME` names the installation on first start.
- A dedicated `AgentStudio2/server` profile is the default. An explicit `STUDIO_GPUI_PROFILE` must be a new directory or a compatible, independently marked service profile. The server refuses a normal desktop profile or an installed-CLI test profile.

Startup consumes the settings before spawning workers. Only the anonymous host startup pipe receives the origin, key file path and name. Provider and shell processes use their usual restricted environment. The server authenticates through the service file, skips desktop sessions, uses its own installation identity and leaves a mismatched saved relay binding untouched. No interactive pairing, desktop notices, shutdown watch, CLI updates or app updates are enabled.

A service manager should run the process in the foreground and restart it after failures. The controller retries a rejected pairing after ten seconds, and the shared bridge handles transient outages. Idle account checks are five minutes apart. On termination the supervisor queues a final disk checkpoint and shuts down the helper. A lost host, incomplete local workspace or fatal startup failure yields a nonzero exit. No provider invocation is replayed by a transport retry.

## Scheduled turns

The service checks usage resets and idle compaction every 15 seconds while a candidate exists. The shared desktop rules in `studio-usage` and `studio-domain` choose the next action. The scheduler tracks changed chats and parked-process snapshots. It rechecks the owning computer, saved history, workflow membership and local sign-in after a quota request, so a delayed response cannot start a cancelled turn or use a replaced account.

A usage error can schedule a continuation. Held, stopped and archived chats stay put. Claude idle compaction is off unless this installation's local preferences contain a positive `idleCompactTokens`. A Viewer cannot opt the server into it. Compaction skips workflows, comparisons, queued messages and busy or exhausted sessions. The generated turn retains the conversation's position and leaves the draft alone.

For sequential comparisons the execution computer advances the next waiting chat after saving a terminal reply. A completion on another computer can trigger a local run, but the service never skips a remote slot. Opening old history or replaying a completed checkpoint cannot trigger the sequence. The relay can send the terminal reply before every member has downloaded. The service holds the live transition while these rows arrive, then discards it if the transfer finishes with any member missing. If the prompt, grouping or local account changes during a write, the service leaves the next chat for the user.

## Optional model fallback

A viewer with working 3D support loads the original model. A device without it can request eight 1600 × 1600 views. To enable this fallback, supply `STUDIO_GPUI_RENDERER` as an absolute path to a trusted Chromium executable in the service environment. Only the service manager sets this path. A missing executable gives the requesting viewer an explicit error on a cache miss. Saved pictures remain available without a browser.

The service creates one temporary browser profile per uncached model and runs the same three.js scene, loaders and lighting as the interactive viewer. It leaves the browser sandbox on, disables external resource access and sends model data through private [Chromium debugging pipes](https://chromium.googlesource.com/chromium/src/+/lkgr/content/browser/devtools/devtools_agent_host_impl.cc). No debugging listener or page URL exposes the model. The browser receives no provider settings or pairing data. Large models travel in chunks and are rendered at their full original detail.

## Verification

```powershell
cargo test --locked --manifest-path service/Cargo.toml
node service/verify.mjs
node service/verify.mjs --renderer
cargo build --locked --bin studio-gpui
node service/verify.mjs --gpui
```

`--release` selects optimized builds. `CARGO_TARGET_DIR` may point to a dedicated absolute build directory. The Node verification uses the repository's relay on literal loopback, a fresh synthetic key and profile, and the staged CLI fixtures from `host/tests`. It checks the service probe, bad configuration, key rotation, exclusive profile ownership, account discovery, remote job streaming, queue delivery, an outage with cancellation, a workflow agent, replacement rejection, restart, a usage reset, idle compaction and sequential comparisons across computers. Test-only control over stdin requires the explicitly marked local service fixture.

With a cached Playwright Chromium, `--renderer` also checks the closed network policy, data textures, a large synthetic asymmetric model spanning multiple pipe frames, eight distinct images and a cache hit after a restart without the renderer.

These tests exercise native processes against synthetic accounts. They cannot certify an installed service manager, production pairing or real provider logins.

### Linux checks on 2026-12-19

A disposable Rust 1.100.1 toolchain on Windows cross-built the standalone executable and fixture CLI for `x86_64-unknown-linux-gnu`, using Zig 0.15.2 as linker with a glibc 2.36 target and Debian ALSA libraries. An isolated QEMU TCG guest booted a Debian 6.1.0-50 cloud kernel with a RAM filesystem and loopback. No host disk, physical network adapter, account data or installed provider was available to the guest.

- The normal `.studio-service` path used a fresh synthetic key file, an explicit `STUDIO_GPUI_PROFILE` and a loopback relay. The probe, missing service switch (exit 2), invalid settings, refusal of a populated unmarked directory (exit 1), computer registration, second-writer refusal, SIGTERM and two restarts passed. The fixture checked the profile JSON and captured output for leakage of its synthetic key.
- The separate `.studio-qa` path used Node 24.19.0 and the Linux build of the synthetic CLI. The same verification body as `node service/verify.mjs` ran against the repository relay, substituting prebuilt executables for the build step. It covered key rotation, a typed remote Codex job, wrong-account and stale-job rejection, queue retry, an outage followed by cancellation, static workflows, the disabled-renderer error, loss of the host after commit, duplicate prevention, quota resumption, negative controls for held, stopped and archived conversations, opt-in idle compaction and sequential comparisons across computers. A first run exposed a short remote reply finishing before sibling chats arrived. The full journey passed after correcting that ordering race. The Rust tests also force out-of-order arrivals, changed prompts, deleted rows, account reassignment and conflicts.

- The isolated model renderer subsequently passed `isolated_browser_accepts_complete_models_and_refuses_external_io` in a Debian QEMU guest as an unprivileged test user with the Chromium sandbox enabled. Chromium Headless Shell used the private debugging pipe without a display server. The test refused an HTTP fetch on loopback, observed no connection, read a data URL, rendered a multi-frame synthetic OBJ and checked the eight distinct encoded images. This was a renderer integration check. The full relay and cache round trip with a renderer was exercised on Windows.

To repeat the direct renderer check as a non-root user on x64 Linux with Debian's Chromium Headless Shell, run from `desktop-gpui` with the locked repository dependencies installed.

```bash
STUDIO_RENDER_TEST=/usr/lib/chromium/chromium-headless-shell cargo test --manifest-path service/Cargo.toml --locked --release --lib isolated_browser_accepts -- --ignored
```

These were emulated Linux checks. Systemd integration, live deployment, installed service providers and production services remain unverified.
