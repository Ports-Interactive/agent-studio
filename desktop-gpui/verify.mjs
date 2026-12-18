// Run from any working directory. The preview has no npm dependencies.
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { smoke } from './qa/smoke.mjs';

if (process.platform !== 'win32') throw new Error('The GPUI preview currently targets Windows.');

const cwd = fileURLToPath(new URL('.', import.meta.url));
for (const args of [
  ['fmt', '--all', '--check'],
  ['clippy', '--release', '--locked', '--all-targets', '--', '-D', 'warnings'],
  ['test', '--release', '--locked'],
  ['build', '--release', '--locked'],
]) {
  console.log('cargo', ...args);
  execFileSync('cargo', args, { cwd, stdio: 'inherit' });
}

const { target_directory: target } = JSON.parse(
  execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], {
    cwd,
    encoding: 'utf8',
  }),
);
await smoke(join(target, 'release', 'studio-gpui.exe'));
