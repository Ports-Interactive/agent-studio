# Unattended computer

The native desktop and the separate `studio-service` executable start the same service controller. The separate executable has no GPUI, tray, foreground chat, sign-in window or desktop installer. Its host uses the same provider adapters and isolated account profiles as the desktop. The Linux native build requires a Rust toolchain, pkg-config and the ALSA development library for the inherited host dependency. No display server is needed to run chats.

## Build and check

Run from `desktop-gpui`.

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

## Verification

```powershell
cargo test --locked --manifest-path service/Cargo.toml
node service/verify.mjs
cargo build --locked --bin studio-gpui
node service/verify.mjs --gpui
```

`--release` selects optimized builds. `CARGO_TARGET_DIR` may point to a dedicated absolute build directory. The Node verification uses the repository's relay on literal loopback, a fresh synthetic key and profile, and the staged CLI fixtures from `host/tests`. It checks the service probe, bad configuration, key rotation, exclusive profile ownership, account discovery, remote job streaming, queue delivery, an outage with cancellation, a workflow agent, replacement rejection and restart. Test-only control over stdin requires the explicitly marked local service fixture.

These tests exercise native processes against synthetic accounts. They cannot certify an installed service manager, production pairing, real provider logins or Linux execution on a Windows build machine.
