import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  constants,
  copyFileSync,
  mkdirSync,
  readFileSync,
  realpathSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// Call only after host/fixture.mjs created a new workspace for this run.
// The original fixture executables can be hard links to a Cargo binary.
export function stageContexts(out) {
  const top = fileURLToPath(new URL('../../../', import.meta.url));
  const workspace = join(out, 'workspace');
  const profile = join(workspace, 'profile');
  const initial = join(workspace, 'cli');
  for (const path of [workspace, profile, initial]) assert.equal(realpathSync(path), path);
  assert(statSync(join(profile, '.studio-qa')).isFile());
  assert.equal(readFileSync(join(profile, '.studio-gpui'), 'utf8').trim(), 'agent-studio/2');
  const target = join(top, 'target', 'context-cli');
  execFileSync(
    'cargo',
    [
      'build',
      '--locked',
      '--manifest-path',
      'src/contexts/qa/cli/Cargo.toml',
      '--target-dir',
      target,
    ],
    { cwd: top, stdio: 'inherit', windowsHide: true },
  );
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const peer = join(target, 'debug', 'context-cli' + suffix);
  const isolated = join(workspace, 'context-cli');
  mkdirSync(isolated);
  for (const name of ['codex', 'claude', 'agy']) {
    copyFileSync(
      name === 'agy' ? join(initial, name + suffix) : peer,
      join(isolated, name + suffix),
      constants.COPYFILE_EXCL,
    );
  }
  writeFileSync(join(profile, '.context-lab'), 'isolated', { flag: 'wx' });
  return isolated;
}

export function verifyOperations(out, required) {
  const ops = new Set(
    readFileSync(join(out, 'workspace', 'profile', 'operations.txt'), 'utf8')
      .trim()
      .split(/\r?\n/),
  );
  for (const op of required) assert(ops.has(op), 'Missing synthetic CLI call ' + op);
}
