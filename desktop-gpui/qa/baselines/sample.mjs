// Run --measure only while holding the computer reservation.
// Start one controller before launching the programs being measured.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { environment, profile } from './isolation.mjs';

export const measure = process.argv.includes('--measure');
export async function meter() {
  if (!measure && !process.argv.includes('--exercise')) return null;
  const dir = profile('gpui');
  const processHandle = spawn(
    join(process.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe'),
    [
      '-NoProfile',
      '-NonInteractive',
      '-ExecutionPolicy',
      'Bypass',
      '-File',
      fileURLToPath(new URL('sample.ps1', import.meta.url)),
      ...(measure ? ['-Measure'] : []),
    ],
    { cwd: dir, env: environment(dir), windowsHide: true, stdio: ['pipe', 'pipe', 'inherit'] },
  );
  const lines = createInterface({ input: processHandle.stdout })[Symbol.asyncIterator]();
  const finished = once(processHandle, 'close');
  const next = async () => {
    const line = await lines.next();
    if (line.done) throw Error('Sampling controller exited');
    return line.value;
  };
  assert.equal(await next(), 'ready');
  return {
    async input(mode, { pid, window, scale, desktop, point }) {
      const [x, y] = point(642, 304);
      const chain =
        mode === 'type' ? await desktop.focused(window.window) : await desktop.hit(x, y);
      assert(
        chain.length && chain.some((w) => w.window === window.window),
        'Expected a target in the private window',
      );
      const args = [
        process.pid,
        pid,
        window.window,
        chain[0].window,
        x,
        y,
        Math.round(scale * 100),
      ];
      assert(args.every(Number.isSafeInteger) && ['type', 'wheel'].includes(mode));
      processHandle.stdin.write([mode, ...args].join(' ') + '\n');
      const result = JSON.parse(await next());
      assert(
        result.pixels > (mode === 'type' ? 50 : 1200),
        mode + ' did not change the test surface (' + result.pixels + ')',
      );
      if (measure)
        assert(
          result.changesMs.length >= (mode === 'type' ? 2 : 4),
          'No visible response to ' + mode,
        );
      return result;
    },
    async observe(pid, action = () => pause(4000)) {
      assert(measure);
      assert(Number.isSafeInteger(pid) && pid > 0);
      processHandle.stdin.write('begin ' + pid + '\n');
      assert.equal(await next(), 'sampling');
      await action();
      processHandle.stdin.write('end\n');
      const record = JSON.parse(await next());
      assert(
        record.live > 0 && record.privateMiB > 0 && record.workingMiB > 0 && record.wallMs > 0,
      );
      return record;
    },
    async close() {
      processHandle.stdin.end();
      const [code] = await finished;
      assert.equal(code, 0);
    },
  };
}
