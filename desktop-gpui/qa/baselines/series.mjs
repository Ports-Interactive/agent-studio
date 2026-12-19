// Hold a single pc_reserve for this whole invocation, after staging
// Windows and building both web clients. Release before reporting results.
import assert from 'node:assert/strict';
import { join, basename, dirname } from 'node:path';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { fresh, out, marker } from './isolation.mjs';

const scripts = dirname(fileURLToPath(import.meta.url));
const [reference, prepared, ...flags] = process.argv.slice(2);
assert.match(reference, /^tauri-build-[a-zA-Z0-9]{6}$/);
assert.match(prepared, /^native-pair-[a-zA-Z0-9]{6}$/);
const measured = flags.includes('--measure');
const streaming = flags.includes('--stream');
const comparisons = streaming ? ['native', 'web', 'delivery'] : ['native', 'web'];
const folders = {
  native: [/^native-pair-[a-zA-Z0-9]{6}$/, 'windows.json'],
  web: [/^web-pair-[a-zA-Z0-9]{6}$/, 'browsers.json'],
  delivery: [/^stream-pair-[a-zA-Z0-9]{6}$/, 'delivery.json'],
};
const rounds = Number(flags.find((x) => x.startsWith('--rounds='))?.split('=')[1] ?? 3);
assert(Number.isSafeInteger(rounds) && rounds > 0);
const dir = fresh('series-');
const runs = [];
console.log('Series', basename(dir));
function run(kind, round, large) {
  const reverse = round % 2 === 0;
  const native = kind !== 'web';
  const tag = [round, large ? 'long' : 'regular', kind].join('-');
  const options = [
    ...(native ? [reference, '--prepared=' + prepared] : []),
    ...(!native && streaming ? ['--stream'] : []),
    ...(reverse ? ['--reverse'] : []),
    ...(large ? ['--long'] : []),
    ...(measured ? ['--measure'] : []),
  ];
  const log = join(dir, tag + '.log');
  const fd = fs.openSync(log, 'wx');
  let result;
  try {
    result = spawnSync(process.execPath, [join(scripts, kind + '.mjs'), ...options], {
      cwd: join(scripts, '../..'),
      stdio: ['ignore', fd, fd],
      windowsHide: true,
    });
  } finally {
    fs.closeSync(fd);
  }
  if (result.error) throw result.error;
  if (result.status !== 0) throw Error('Journey failed, see ' + log);
  const folder = /^Passed (.+)$/m.exec(fs.readFileSync(log, 'utf8'))?.[1].trim();
  assert(folder && dirname(folder) === out && fs.realpathSync.native(folder) === folder);
  const name = basename(folder);
  assert.match(name, folders[kind][0]);
  assert.equal(fs.readFileSync(join(folder, '.studio-reference'), 'utf8'), marker);
  if (measured) fs.accessSync(join(folder, folders[kind][1]));
  runs.push({ kind, round, large, reverse, name });
  fs.writeFileSync(
    join(dir, 'series.json'),
    JSON.stringify({ reference, prepared, measured, streaming, rounds, runs }, null, 2),
  );
  console.log('Passed', tag, name);
}

for (let round = 1; round <= rounds; round++) {
  for (const large of round % 2 ? [false, true] : [true, false]) {
    for (const kind of comparisons) run(kind, round, large);
  }
}
console.log('Complete', basename(dir));
