# Native window services

`studio-platform` belongs in the native application process. It owns the Windows tray icon, taskbar overlay, modal file dialogs and a window watchdog. The 1.x storage, provider, reservation, resource, notification and shutdown commands remain in [studio-host](../host/README.md). Neither library needs a Tauri window. Keep both dependencies out of the browser target.

## Wiring a GPUI window

1. Dispatch `studio_host::run_helper() || studio_platform::run_helper()` before creating any UI. Return from main when either reports true.
2. Given the explicit native profile directory, try `studio_platform::activate_existing(&profile)` before opening a writer. A successful request brings the existing window forward and the second launch can exit. The host enforces single-writer access, including a race with another launch.
3. After the host starts, call `Shell::start(&profile, Options::default())` on a worker. Subscribe to `shell.events()` before creating the main window. `Shell` is a clonable handle. Each subscription receives all subsequent events.
4. Obtain the native window handle through GPUI's raw window handle implementation. Pass its integer value to `shell.attach(hwnd)` after creation. Call `shell.detach(hwnd)` on destruction, including a window replaced during recovery. The service rejects handles belonging to other processes.
5. Return `shell.request_close()` from the window's close callback. A false result keeps the window and its host alive. This only happens if hiding succeeded and an installed tray icon can bring it back. When exiting, finish the normal draft-save path and call `shell.shutdown()` and `client.shutdown()` on a worker.
6. Send `shell.heartbeat(visible, open_chat_id)` from the window every five seconds. Use `heartbeat_with` to include a `PageHealth` sample when available. Pass the same visibility and current chat to the host with `native_window`. The chat identifier stays in memory and is excluded from reports.
7. For pending alerts, call `shell.set_badge(count)`. A zero count clears the overlay. The original Windows overlay worker coalesces changes while Explorer is busy. The host sends `studio-show-window` followed by `studio-notification-open` for a clicked notification. Call `shell.show()` for the first and route the chat in the second.

| Event | Window owner |
| --- | --- |
| `Show` | The service already requested a restore. Activate GPUI and update visibility. |
| `Hidden` | Update visibility, keep live work running. |
| `Reload` | Rebuild the view, keep the host, call `native_reload`, then read `app_session` and follow `live_runs`. |
| `Quit` | Finish pending saves, close the main window and release both services. |
| `Failure(message)` | Display the failure. If the tray worker stopped, a normal close exits. |

`shell.window_behavior()` returns the 1.x tray setting and availability. `shell.set_close_to_tray(enabled)` writes `tray.json` atomically in the profile and returns a receiver. Await the result on a worker. Removing the icon restores a hidden window. Reload window in the tray requests a restore before rebuilding the editors, including when the window is minimized. Automatic watchdog recovery leaves visibility alone. A restarted Explorer receives a fresh icon, or the window reappears when registration fails.

`pick_folder()`, `pick_files()`, `save_file("name.ext")` and `dialog(Dialog::file().title("Open image").filter(FileType::new("Image", &["jpg", "png"])))` return receivers. Each dialog runs in its own COM apartment with the app window as owner. An empty successful selection means cancellation. Errors are distinct. Path, filter and filename handling preserve Unicode.

## Recovery and isolation

A worker checks the attached Windows message loop once a second. It distinguishes three consecutive failed requests, a blocked loop for ten seconds and a visible UI silent for sixty seconds. Intervals spent asleep are ignored. Visible foreground drawing health uses the same rules as the 1.x watch. Reports in `diagnostics/` include one incident per outage and the time until recovery. `shell.record_stall(after, pending)` accepts command names and wait durations. `shell.record_minutes(reason)` records the last ten minutes of samples.

The separate minidump helper accepts only the calling process as its parent, checks the same executable and writes only under a marked native profile. Diagnostic data stays on the computer. No registry setting, login item, automatic launch at sign-in or updater is installed.

A profile created by `Client::start_with_cli_dir` or `Client::start_with_installed_clis` forces OS isolation, as does `Options::isolated()`. This mode uses a hidden message window for lifecycle checks and disables Explorer icon registration, taskbar COM calls, visible file pickers, window visibility changes and memory dumps. Use the host fixture to create a disposable profile. The offline preview needs no platform services.

Windows is the implementation target. Other platforms return an unavailable tray and picker, keep ordinary close behavior and skip Windows-specific probes. Web/mobile input, navigation, notifications and installation belong in the browser adapter.

## Checks

Run these from the repository root.

```powershell
cargo fmt --manifest-path desktop-gpui/platform/Cargo.toml --check
cargo clippy --manifest-path desktop-gpui/platform/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path desktop-gpui/platform/Cargo.toml --locked
```

Windows, 2026-12-18. Twenty-one tests passed. These include a real hidden message window, duplicate activation, handle checks, all eight profile marker combinations, message responsiveness, quit/restart, retained settings, failed writes, icon decoding, command sanitization, outage recovery and synthetic badge coalescing. The inherited opt-in test that shows a taskbar window remains ignored. No visible tray or dialog interaction, minidump, real notification, sign-in item change or physical device test was performed.
