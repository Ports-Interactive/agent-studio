# Matched Windows and phone comparisons

These scripts exercise the actual GPUI windows, the original Tauri window and both release PWAs on Windows x64. See [results](../../BASELINES.md). Run each preparation command to completion before reserving the PC. Use a clean checkout with the locked Node dependencies, Playwright Chromium and WebKit, the Windows build tools and the locked Tauri dependencies in the Cargo cache.

## Prepare

From the repository root, build Svelte first. This builds the normal static site locally.

```powershell
npm.cmd run build
node desktop-gpui/verify.mjs
Set-Location desktop-gpui
node web/build.mjs
node qa/baselines/build-reference.mjs
```

The last line prints a fresh `tauri-build-…` directory. Use only the final directory name. The reference compiles a copy of tracked 1.x sources under ignored artifacts with the same dependency set and a separate application ID. Windows known folders are redirected to a marked test root. Startup validates the path and identifier. No credential store, WSL enumeration, notification registration or unrestricted provider discovery takes part. The CLI and local directories are synthetic on both sides. The comparison measures these isolated builds. No release configuration or normal app data is edited.

```powershell
$reference = Read-Host 'Reference directory name'
node qa/baselines/native.mjs $reference --exercise
node qa/baselines/web.mjs --rest
node qa/baselines/web.mjs --long
```

The `--rest` check observes WebGL or WebGPU calls and animation scheduling on a stationary signed-in transcript. It requires the page to stop requesting and drawing frames for a sequence of compositor callbacks. All journeys check for a single delivery of the main WebAssembly program, including the first install. The drawing probe runs only in unmeasured checks. A quiet canvas alone does not establish low process CPU.

Confirm the journeys pass. Keep the printed `native-pair-…` directory name for the staged executable. The native input check captures only a window whose process ID, HWND and private desktop match this test. The browser runs use a separate instance, login, cache and loopback relay per client. Rerun preparation when either build changes.

To exercise simultaneous replies, pass the staged pair and the same reference. The second run opens a 1,994-message conversation. Each program gets two fresh disposable profiles across the two runs.

```powershell
$pair = Read-Host 'Directory name from native --exercise'
node qa/baselines/delivery.mjs $reference "--prepared=$pair"
node qa/baselines/delivery.mjs $reference "--prepared=$pair" --long
```

The regular composer submits two messages. A synthetic Claude CLI keeps both streams active, releases 72 prose and Rust samples per chat in 360 deltas, then waits for the driver. The test checks visible intermediate and final markers, triggers explicit saves by toggling the pin, checks v4 files for ordering and separation and reopens both completed replies in a new process. This tests the real adapters and UI with repeatable input. It does not exercise account authentication or provider latency.

Only during a performance reservation, add `--measure` to record `delivery.json`. First and last marker timings start before the driver releases a held delta and end after the first matching window capture. They include the CLI's 4 ms signal polling interval and capture time. The background return also requires the correct chat header and starts at the sidebar click. The streaming interval covers both bursts, ending before the last marker. It includes the two synthetic child processes and excludes the external driver.

For the corresponding phone journey use both installed browser engines from Playwright. Omit `--long` for the shorter thread or pass `--reverse` to launch GPUI first. Each client has a separate workspace and a real disposable 1.x relay.

```powershell
node qa/baselines/web.mjs --stream
node qa/baselines/web.mjs --stream --long --reverse
```

The pages must keep the draft while the computer is offline and allow sending when its heartbeat arrives. After a Chromium swipe the driver explicitly returns to the end before the host appears. Each PWA submits two real jobs from separate projects. A synthetic computer checks routing, holds each reply open while its clock advances, sends 24 cumulative updates with three samples each and releases distinct end markers. The driver checks both active views, both completed views and every character in both authoritative relay records. No real provider runs here.

With a reservation, adding `--measure` records browser delivery in `browsers.json`. Arrival starts immediately before the response PUT or the return tap. It ends two animation callbacks after the marker appears in the visible log, including the observer and relay overhead. These observations are separate from the native capture timings. Use the standard series below for ordinary idle and switching comparisons.

## Measure

Set the name from the Windows journey in that same console.

```powershell
$prepared = Read-Host 'Native pair directory name'
```

In Agent Studio, inspect `pc_status`, then hold a computer reservation with `pc_reserve` for the series. Wait for the window to open. Start the following command immediately. Release with `pc_release` when it exits, including on failure.

```powershell
node qa/baselines/series.mjs $reference $prepared --measure
```

The three rounds alternate execution order and exercise each size in each client. Never add `--measure` outside the reservation. Without the flag the driver exercises functionality only. Add `--stream` to include the two concurrent reply journeys for every pair. This is a separate native run and a continuation of each browser journey after the scroll check. The report validates the matched data sizes, staging paths and launch order before including them. Compare arrival times only within one platform. Shorter diagnostic runs may use `--rounds=1`. Each launch gets a new profile followed by an in-place warm restart. A fresh profile does not clear operating system file caches.

Each warm client displays the same conversation without input for both visible samples. The first four-second observation begins after a 1.8 second pause. The second begins after 3.5 more seconds with the same document still visible. The first captures any work still happening shortly after opening the conversation. The second measures whether it persists. Older reports without the second interval leave those numbers empty.

For a separate longer Chromium investigation under a reservation use `node qa/baselines/web.mjs --chromium --measure --idle-detail`. This adds diagnostic counters to both standard intervals and takes two more four-second samples after pauses of 3.5 and 6.4 seconds. Each interval records CPU for processes that existed at both ends, counting newcomers and exits separately, and main-frame counters from Chromium. It also counts animation frame requests and WebGL drawing calls or WebGPU submissions by the top-level document. The observer schedules no animation callbacks during the measured intervals. Task and script times can overlap. See `browsers.json` in the resulting directory. Do not mix these diagnostic runs with the standard matched series.

## Review

After release, read the interference report. The report command expects the name `series-…` from the completed run. Output goes to that folder in `artifacts/gpui`. Incomplete or duplicate pairs fail validation.

```powershell
$series = Read-Host 'Series directory name'
node qa/baselines/report.mjs $series
```

- `series.json` identifies the paired window and browser directories, their order and which generated workspace they used. Look at each pair's log for its corpus folder. Both clients within a pair receive the same serialized data.
- `windows.json` and `browsers.json` keep the individual observations. `summary.json` and `measurements.csv` give median, nearest-rank p95, range and sample count. Keys, frame intervals and capture costs pool all observations. Inspect individual runs for outliers.
- Window launch runs from process creation request to the native window, then the first capture that shows the welcome screen. Chat changes run from return of the click helper through pixels with the new title and chat body. The driver captures settled screens separately. The Windows typing probe posts two bursts of three characters and waits for new text pixels. Scrolling uses 24 wheel steps and records changed captures. Capture costs and wheel delivery intervals are included to interpret the observed gaps.
- Browser navigation ends two animation callbacks after the password field or restored editor appears. The switch probe observes the requested last message after touch release. The typing probe observes two animation callbacks after each input. Only Chromium supports the mobile swipe used here. Both clients receive the same 372 px drag. Of the 225 ms observation after motion, 180 ms is spent holding the finger still before release to keep a fling from consuming the next tap. The test also checks visible feed changes. These browser callbacks and Windows captures are proxies for presentation. Physical input latency and iPhone frame delivery need separate device checks.
- Private bytes and working sets sum the process tree, including child renderers and workers. Working sets can count shared pages more than once. CPU is shown as a percentage of a single logical core and of the whole machine. GPU is the busiest matching PDH engine averaged over the interval. Missing GPU samples stay blank. The browser totals include the browser itself and exclude the relay. Chromium uses the QA suite’s SwiftShader settings. Compare clients within an engine.
