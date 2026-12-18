// Native test harness and QA package. No signing, installation or publishing.
import { spawnSync } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from '../host/tests/qa.mjs';
import { packagePreview } from './package.mjs';

const cwd = dirname(fileURLToPath(import.meta.url));
const temp = join(cwd, 'target', 'tmp');
await mkdir(temp, { recursive: true });
process.env.CARGO_NET_OFFLINE = 'true';
for (const command of [
  ['fmt', '--all', '--check'],
  ['clippy', '--locked', '--offline', '--all-targets', '--', '-D', 'warnings'],
  ['test', '--locked', '--offline'],
]) {
  const result = spawnSync('cargo', command, {
    cwd,
    windowsHide: true,
    stdio: 'inherit',
    env: { ...process.env, TEMP: temp, TMP: temp, TMPDIR: temp },
  });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
const optimized = process.argv.includes('--optimized');
const harness = (await build({ optimized })).get('journeys');
const preview = await packagePreview(harness, true);
console.log(
  'Verified isolated startup fixture archive, contents and probe outcomes.',
  optimized ? 'Optimized' : 'Debug',
  preview.sha256,
);
