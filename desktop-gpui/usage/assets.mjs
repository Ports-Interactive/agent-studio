import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const cwd = fileURLToPath(new URL('./', import.meta.url));
const target = 'wasm32-unknown-unknown';
export function buildUsage(out, bindgen, { debug = false } = {}) {
  out = resolve(out);
  mkdirSync(out, { recursive: true });
  const cargo = (...args) =>
    execFileSync('cargo', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  const root = JSON.parse(
    cargo('metadata', '--locked', '--no-deps', '--format-version=1'),
  ).target_directory;
  cargo(
    'build',
    '--locked',
    '--target',
    target,
    '--example',
    'usage_worker',
    ...(debug ? [] : ['--release']),
  );
  execFileSync(
    bindgen,
    [
      '--target',
      'web',
      '--no-typescript',
      '--remove-name-section',
      '--remove-producers-section',
      '--out-dir',
      out,
      '--out-name',
      'usage',
      join(root, target, debug ? 'debug' : 'release', 'examples', 'usage_worker.wasm'),
    ],
    { stdio: 'inherit' },
  );
  copyFileSync(join(cwd, 'worker', 'usage-worker.js'), join(out, 'usage-worker.js'));
  return ['usage-worker.js', 'usage.js', 'usage_bg.wasm'];
}
