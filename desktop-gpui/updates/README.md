# Desktop updates

`studio-updates` implements the native 1.x app update contract without Tauri or a WebView. It reads the desktop version from `desktop-gpui/Cargo.toml` and uses the existing configured public verification key and signed-version requirement in `src-tauri/tauri.conf.json`. Nothing here edits either file.

## Eligibility

An ordinary checkout, including a release-mode build of the current development version, cannot fetch or install updates. An eligible package must have a numeric release version, release compilation without debug assertions, the correct target and the package builder's compile-time `STUDIO_GPUI_BUNDLE` label. A runtime environment variable cannot turn an unbundled build into an installed one. Server mode, verification profiles, unclassified roots and non-native marker combinations are ineligible. Debian and RPM installations use their package manager. The browser has no updater controls.

| Bundle | Manifest target |
| --- | --- |
| nsis | windows-x86_64-nsis |
| msi | windows-x86_64-msi |
| appimage | linux-x86_64-appimage |
| app | darwin-x86_64-app or darwin-aarch64-app |

Each eligible installation checks Stable or Beta after 30 seconds, then every six hours or an hour after failure. It writes the selected channel atomically to the device profile's `updates.json`. Changing channel cancels the old check, retires progress and pending package together, then checks the new channel. An older feed marks the current install ahead. Progress is published at most every 250 ms while downloading. Notes stay plain text.

A package must match the configured GitHub repository, release tag, target-specific filename, public key, authenticated minisign trusted comment, exact signed numeric version and bundle type. Signed-version checks happen after signature verification. Only newer packages stay ready in memory. There are no unsigned development feeds or token inputs.

## Lifecycle

`Updates::start(root, mode, owner)` belongs to the desktop's startup worker after the native host has acquired the profile lock. Eligible copies run a dedicated worker. Other copies open no updater files or connections and create no timer or thread. `request` queues actions with a completion callback. `Owner` supplies native activity, a preparation barrier, rollback and `studio-app-update` status events.

| Action | IPC name | Input |
| --- | --- | --- |
| Status | app_update_status | `{}` |
| Check | check_app_update | `{}` |
| SetChannel | set_app_update_channel | `{"channel":"stable"}` or `{"channel":"beta"}` |
| Install | install_app_update | `{"relaunch":true}` for Restart, `{"relaunch":false}` for idle quit |

The UI saves and publishes pending workspace changes before requesting installation. The native host refuses active local replies and screen jobs, closes admission, releases background services and rechecks before starting the installer. A failed restart restores the package and resumes admission. Success returns a null response and the app should exit. Ordinary `stop()` cancels checks and waits for the worker, with no implicit installation. Keeping the app in the tray never installs an update.

Windows uses passive NSIS or MSI parameters, a random temporary path, and a read lease across byte comparison and ShellExecute. Linux replaces a running AppImage by rename on its own volume. macOS stages the signed app archive beside the old bundle before replacement. The Unix restart helper waits for the desktop process to release its profile.

## Verification

Run from `desktop-gpui/updates`.

```powershell
cargo fmt --check
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

Windows tests cover 17 scenarios including synthetic legacy and prehashed minisign signatures generated with a disposable in-memory key, modified files, forged comments, wrong keys, rollback attempts, channel cancellation, progress, automatic intervals on a virtual clock, active-work races, idle quit, transient failures, settings and Windows invocation arguments. Tests inject in-memory release responses and a recording installer. They never contact a production feed or execute a real installer. Unix platform code and real signed bundle upgrades require separate platform and release verification. No installer, release, deployment or update configuration change is authorized by these checks.
