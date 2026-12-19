import { test } from 'node:test';
import { once } from 'node:events';
import { spawn, spawnSync } from 'node:child_process';
import { constants, copyFileSync, unlinkSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { fresh } from './baselines/isolation.mjs';
import { guardFixture } from './fixture-guard.mjs';

test(
  'a failed driver closes its own copy, ignores other images and rejects paths outside QA',
  {
    skip: process.platform !== 'win32',
  },
  async () => {
    assert.throws(() => guardFixture(process.execPath));
    const folder = fresh('product-');
    const exe = join(folder, 'studio-gpui.exe');
    copyFileSync(process.execPath, exe, constants.COPYFILE_EXCL);
    const waiting = 'setTimeout(() => process.exit(10), 60000)';
    const children = [exe, process.execPath].map((program) =>
      spawn(program, ['-e', waiting], { cwd: folder, windowsHide: true, stdio: 'ignore' }),
    );
    try {
      await Promise.all(children.map((child) => once(child, 'spawn')));
      const ended = once(children[0], 'exit');
      const driver = spawnSync(
        process.execPath,
        [
          '--input-type=module',
          '-e',
          [
            'import {guardFixture} from ' +
              JSON.stringify(new URL('./fixture-guard.mjs', import.meta.url).href),
            'const guard=guardFixture(process.argv[1])',
            'for (const id of process.argv.slice(2)) guard.watch(Number(id))',
            "Promise.reject(new Error('Unexpected route error'))",
          ].join('\n'),
          exe,
          ...children.map((child) => String(child.pid)),
        ],
        { cwd: folder, windowsHide: true, encoding: 'utf8' },
      );
      assert.equal(driver.status, 1);
      assert.match(driver.stderr, /Unexpected route error/);
      assert.doesNotMatch(driver.stderr, /Command failed/);
      const [code] = await ended;
      assert.notEqual(code, 10, 'Expected the fixture to be stopped by its driver');
      assert.equal(children[1].exitCode, null);
      process.kill(children[1].pid, 0);
    } finally {
      await Promise.all(
        children.map(async (child) => {
          if (child.exitCode !== null || child.signalCode) return;
          const ended = once(child, 'exit');
          child.kill();
          await ended;
        }),
      );
      unlinkSync(exe);
    }
  },
);
