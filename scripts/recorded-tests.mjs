// Runs the page's unit tests with some of its files in other words, as the scripts do that record what the
// page answers for the app's port to be compared with: sync-merge-cases.mjs, send-cases.mjs,
// workflow-cases.mjs, reply-record-cases.mjs and job-event-cases.mjs.
//
// Only these tests read those words (recorded-tests.config.ts). The files stay as they are, so a page that is
// built meanwhile has no recorder in it, and a run that is ended leaves none behind. Vitest's own command runs
// them: for a script that starts it otherwise, each of its workers is a test run of its own to the app's limit
// for heavy work, and some thirty of them keep every other chat waiting.
import { spawnSync } from 'node:child_process';
import { rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

/**
 * Runs the tests in `src/lib`, which read the text beside each path of `words` in the place of that file.
 * Says whether all of them passed: one that failed has recorded what it asked all the same.
 */
export function testsRead(words) {
  const held = join(tmpdir(), `recorded-tests-${process.pid}.json`);
  writeFileSync(held, JSON.stringify([...words].map(([file, text]) => [resolve(file), text])));
  const run = ['vitest', 'run', 'src/lib', '--config', 'scripts/recorded-tests.config.ts'];
  const env = { ...process.env, RECORDED_TESTS: held };
  const { status, error } = spawnSync('npx', run, { stdio: 'inherit', shell: true, env });
  rmSync(held, { force: true });
  if (error) throw error;
  return status === 0;
}
