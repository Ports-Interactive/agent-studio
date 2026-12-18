// Record the bundled GPUI workload without changing the user's interactive desktop.
import { hiddenDesktop } from '../../scripts/hidden-desktop.mjs';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, writeFileSync, readFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

const folder = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(folder, { recursive: true });
const out = mkdtempSync(join(folder, 'native-reference-'));
const top = fileURLToPath(new URL('../', import.meta.url));
const target = JSON.parse(
  execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], {
    cwd: top,
  }),
).target_directory;
const exe = resolve(target, 'release', 'studio-gpui.exe');
const turns = JSON.parse(readFileSync(join(top, 'assets', 'snapshot.json'))).length;
const measure = process.argv.includes('--measure');
const results = [];
console.log(out);
const timer = () => performance.now();

async function sample(index) {
  const dir = mkdtempSync(join(out, 'sample-'));
  const panic = join(dir, 'panic.txt');
  const desktop = hiddenDesktop({
    ...process.env,
    STUDIO_QA_SCROLL: '1',
    STUDIO_PREVIEW_LOG: panic,
    STUDIO_GPUI_DEMO: '1',
    TEMP: dir,
    TMP: dir,
  });
  let pid, handle, frame;
  const until = async (ready) => {
    const deadline = Date.now() + 30000;
    do {
      if (existsSync(panic)) throw new Error(readFileSync(panic, 'utf8'));
      const window = (await desktop.windows(pid)).find(
        (w) => w.visible && w.title.startsWith('offset='),
      );
      if (window) {
        handle = window.window;
        const data = Object.fromEntries(window.title.split(' ').map((kv) => kv.split('=')));
        frame = {
          window,
          width: +data.width,
          height: +data.height,
          items: +data.items,
          max: +data.max,
          offset: +data.offset,
          scale: +data.scale,
        };
        if (ready(frame)) return;
      }
      await pause(15);
    } while (Date.now() < deadline);
    throw new Error('No qualifying window. Last frame ' + frame?.window.title);
  };
  const click = async (x, y) => {
    const { window, scale, width } = frame;
    const target = await desktop.click(
      Math.round(window.x + (window.width - width * scale) / 2 + x * scale),
      Math.round(window.y + y * scale),
    );
    assert.equal(target.window, handle);
  };
  const shot = async (name) => {
    if (measure) return;
    await pause(500);
    await desktop.picture(handle, join(out, name + '.png'));
  };
  const usage = () => {
    assert(Number.isSafeInteger(pid) && pid > 0);
    return JSON.parse(
      execFileSync(
        'powershell.exe',
        [
          '-NoProfile',
          '-NonInteractive',
          '-Command',
          '$p=Get-Process -Id ' +
            pid +
            ' -ErrorAction Stop; $started=$p.TotalProcessorTime.TotalMilliseconds; $t=[Diagnostics.Stopwatch]::StartNew(); Start-Sleep -Milliseconds 3500; $p.Refresh(); [pscustomobject]@{cpuMs=$p.TotalProcessorTime.TotalMilliseconds-$started;wallMs=$t.Elapsed.TotalMilliseconds;workingSet=$p.WorkingSet64;privateBytes=$p.PrivateMemorySize64;peak=$p.PeakWorkingSet64} | ConvertTo-Json -Compress',
        ],
        { windowsHide: true },
      ),
    );
  };
  try {
    await desktop.windows(process.pid); // exclude the desktop helper's own startup
    const start = timer();
    pid = await desktop.start(exe, dir);
    await until((f) => f.items === 1 && f.scale > 0);
    const firstMs = timer() - start;
    await desktop.activate(handle);
    const { window, scale, width, height } = frame;
    assert(
      await desktop.place(
        handle,
        0,
        0,
        Math.round(window.width + (1200 - width) * scale),
        Math.round(window.height + (760 - height) * scale),
      ),
    );
    await until((f) => Math.abs(f.width - 1200) < 1 && Math.abs(f.height - 760) < 1);
    await shot('start');
    await pause(450);
    const toLong = timer();
    await click(120, 460);
    await until((f) => f.items === turns && f.max > 0 && f.offset === f.max);
    const longMs = timer() - toLong;
    await shot('long');
    if (measure) {
      await pause(800);
      const idle = usage();
      await desktop.show(handle, 0);
      await pause(500);
      const hidden = usage();
      await desktop.show(handle, 4);
      results.push({ index, firstMs, longMs, scale, turns, idle, hidden });
      writeFileSync(join(out, 'samples.json'), JSON.stringify(results, null, 2));
    } else {
      await click(frame.width - 108, 68);
      await until((f) => f.offset === 0);
      await shot('first');
    }
  } finally {
    try {
      if (handle) await click(frame.width - 21, 22).catch(() => {});
      await pause(400);
      if (pid && handle && (await desktop.windows(pid)).some((w) => w.window === handle))
        process.kill(pid);
    } finally {
      desktop.close();
    }
  }
}
for (let i = 0; i < (measure ? 3 : 1); i++) await sample(i);
console.log('Native reference journeys passed');
