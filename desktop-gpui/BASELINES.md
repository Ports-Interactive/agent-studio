# Performance measurements

The [matched Windows and phone results](qa/baselines/2026-12-19.md) supersede the separate preview measurements below for comparisons. They cover all 12 pairs, including long chats. Outside CPU activity affected the reserved window. Repeat after addressing idle CPU and the browser download and startup regressions. Use the [reproduction steps](qa/baselines/README.md).

## Measurements before migration

2026-12-18 UTC, source `a77256d`. Benchmarks ran in one Agent Studio computer reservation lasting 101 seconds. These are starting points for regression checks on this Windows PC. The starting workloads, switches and memory counters differ. They cannot establish a speedup.

## Production 1.x UI

Run `npm.cmd run build` then `node desktop-gpui/qa/reference.mjs` for screenshots. Only in a computer reservation add `--measure`. The script serves the unmodified build on loopback and creates a new Playwright context, asset cache, storage and relay for each sample. The desktop uses the 1.x simulated Tauri API with a 1200 × 760 CSS viewport. The mobile tests use a real local 1.x relay and a 390 × 844 simulated phone. Both use the same 2,429,320 byte synthetic v3 file from `tests/large-workspace.ts`. These are browser results. No installed Tauri process, production provider or physical phone was involved.

| Browser | Runs | Sign-in ms | Composer ms | Reload ms | Open chat ms | Input median / p95 ms | Retained JS MiB | Idle renderer task ms/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chromium 153 desktop | 3 | — | 187.1 | 59.9 | 85.7 | 16.5 / 31.7 | 26.3 | 0.77 |
| Chromium 153 phone | 3 | 159.3 | 297.6 | 122.9 | 60.9 | 25.0 / 32.5 | 21.8 | 1.09 |
| WebKit 26.6 phone | 2 | 207–248 | 1199–1261 | 444–489 | 131–143 | 28 / 30 | — | — |

Medians of complete runs, or range for two. Use browser navigation start to a laid out password field or composer, including scripted pairing on first mobile open. Reload restores a session. Open measures the sidebar click to the frame after 34 messages are in the DOM. Input measures each of 15 input events per run to the second animation callback, pooled across successful runs. During 24 wheel inputs per desktop run, 168 animation callback gaps had median 16.6 ms and p95 17.9 ms. Neither callback metric measures physical display latency. Chromium heap after GC and idle task time over 3.5 s use CDP. WebKit's third run recorded a page error about access control on a loopback object URL, excluded even though it reached typing. Preserve this failure for investigation. The harness now waits for fonts and painting before reload and checks the error list before writing a sample. Repeat with the candidate.

## Initial GPUI fixture

`node desktop-gpui/qa/native-reference.mjs` runs a private Windows desktop. With `--measure`, three independent process starts produced a median 256.9 ms from launch request to the first reported layout and 592.2 ms from scripted activation of the 997-turn chat through final measured scroll extent at the end. 1200 × 760 logical pixels at 150% scale. Median process working set 215.1 MiB, private bytes 265.1 MiB, peak working set 588.1 MiB. Over 3.5 s the visible process used 406 ms CPU and the hidden one 16 ms, medians. These process numbers include window and renderer work.

`node desktop-gpui/qa/measure-web.mjs` measured the initial GPUI demo at 21,836,325 wasm bytes (7,080,562 gzip). Median of three Chromium runs 213 ms fresh, 347 ms reload, 19 ms switch. WebKit 1074 ms fresh, 892 ms reload, 56 ms switch. Initial linear memory 10,420,224 bytes in both, 12,648,448 and 12,255,232 after switching respectively. Linear memory omits browser, JavaScript and GPU allocations.

Raw local records under ignored `artifacts` include `gpui/reference-measure-0DELR2/samples.json` (exclude index 2 WebKit), `gpui/native-reference-uWpw3o/samples.json`, `web-metrics.log`, `reference-metrics.log` and `native-metrics.log`. Images in `gpui/reference-cH0qpB`, `gpui/native-reference-yQsUfK` and `gpui/web-WJySsQ`. Regenerate from source on another machine.

## Still required

Repeat the paired comparisons after corrections and add concurrent streaming, further workspace growth, hardware presentation and physical phone measurements. Review each regression before recommending adoption.
