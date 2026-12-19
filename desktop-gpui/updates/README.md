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

Settings and the sidebar present the same native package. The restart action records that package, captures the active draft and waits for workspace, draft and workflow save acknowledgments. A failed save keeps the editor open. A replacement package invalidates the pending restart. Local replies, workflows, sign-ins, unsent attachments, unsaved instruction edits and in-flight operations can block the action. The native host checks local replies and screen jobs again, excludes new work during installation and protects both scheduled and manual CLI updates from interruption. A failed restart restores the package and resumes admission. Success returns a null response and completes the normal host shutdown. Ordinary `stop()` cancels checks and waits for the worker, with no implicit installation. Hiding the window in the tray never installs an update.

Settings ends with About on both targets. It shows the running version and parses the bundled changelog when first opened. Notes and inline code stay inert. The first five releases are shown initially. Show all releases expands the complete list. Only a verified local desktop has update actions.

## Isolated UI checks

After a debug application build run the following from `desktop-gpui` on Windows. For the paired checks build the PWA first.

```powershell
node qa/workspace-native.mjs --debug --app-updates
node qa/workspace-native.mjs --debug --cli-updates
node qa/workspace-native.mjs --debug --window
node web/build.mjs
node qa/workspace-native.mjs --debug --about
```

The app update journey requires a new marked QA profile, an isolated CLI directory, the probe and an explicit test flag. It supplies scripted command replies and update events under the profile's temporary directory. It verifies exact request arguments and installer intent by exclusive receipt creation. No installer, channel file, credentials or outside endpoint is used. The exercise covers late channel replies, a failed check, progress, release notes, a refused restart, unsaved edits, an active synthetic reply and a withheld draft file. It then restores the draft file, restarts the isolated desktop, opens the same chat in History and checks an idle quit without relaunch. The separate About check uses the regular unavailable path and checks the release and item counts, disclosure controls and the absence of update controls on the paired Viewer. Chromium and WebKit use phone emulation.

Windows uses passive NSIS or MSI parameters, a random temporary path, and a read lease across byte comparison and ShellExecute. Linux replaces a running AppImage by rename on its own volume. macOS stages the signed app archive beside the old bundle before replacement. The Unix restart helper waits for the desktop process to release its profile.

## Verification

Run from `desktop-gpui/updates` with Node.js 24 and the Rust toolchain.

```powershell
cargo fmt --check
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
node verify.mjs
node verify.mjs --optimized
```

Windows tests cover 18 scenarios including synthetic legacy and prehashed minisign signatures generated with a disposable in-memory key, modified files, forged comments, wrong keys, rollback attempts, channel cancellation, progress, automatic intervals on a virtual clock, active-work races, idle quit, transient failures, settings and Windows invocation arguments. A compatibility test passes synthetic packages to the existing `scripts/release.ts` staging function and verifies every supported target against its actual manifest. Tests inject in-memory release responses and a recording installer. They never contact a production feed or execute a real installer. Unix platform code and real signed bundle upgrades require separate platform and release verification. No installer, release, deployment or update configuration change is authorized by these checks.

## Portable package smoke

`node verify.mjs` also builds the native host test harness, creates an archive clearly labelled as a startup fixture, extracts it, verifies each file by SHA-256 and runs only the packaged `--check-startup` helper against fresh synthetic directories, invalid paths and a pre-existing sentinel. This verifies the actual host helper without launching a desktop, session or installer.

The `--optimized` check repeats these probes against a release-mode host. The packager checks for a contiguous `--check-startup` marker before it executes anything. Rust can otherwise fold the argument comparison into shorter constants and trigger `Build must support standalone --check-startup` on a working release binary. Keep the full marker referenced by the runtime comparison and run both checks when changing startup or packaging.

After building the desktop, the following commands package a local GPUI build from the repository root. Omit the binary path to use the release-mode build.

```powershell
node desktop-gpui/updates/package.mjs desktop-gpui/target/debug/studio-gpui.exe
```

The result is a fresh portable ZIP on Windows or tar.gz on Unix under `updates/target/packages`, with a SHA-256 file, per-file manifest and a launcher that selects a separate profile beside the unpacked executable. The same extraction and startup checks run on the application itself. The output is unsigned and unsuitable for the release feed. The script does not open a window, contact update servers or sign, install or publish anything. It expects a system tar with ZIP support on Windows.
