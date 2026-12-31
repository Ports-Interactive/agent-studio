// node scripts/release/split-tests.mjs <test program> <parts> [filter]: the arguments for each part of a Rust test program run
// side by side, a line each, so that every test runs in exactly one. What the filter finds makes one more part by itself. A filter matches anywhere in a test's name, so a
// part skips what the parts before it match, and the last takes all that is left.
import { execFileSync } from 'node:child_process';
const [program, parts, apart] = process.argv.slice(2);
const all = execFileSync(program, ['--list', '--format', 'terse'], {
  encoding: 'utf8',
  maxBuffer: 1 << 28,
})
  .split(/\r?\n/)
  .filter((line) => line.endsWith(': test'))
  .map((line) => line.slice(0, -6));
const names = all.filter((name) => !apart || !name.includes(apart));
const counts = new Map();
for (const name of names) {
  const top = `${name.split('::')[0]}::`;
  counts.set(top, (counts.get(top) ?? 0) + 1);
}
const share = names.length / Number(parts);
const sets = [];
const left = [...counts].sort((a, b) => b[1] - a[1]);
for (let part = 1; part < Number(parts); part++) {
  const set = [];
  let sum = 0;
  for (let at = 0; at < left.length;) {
    if (!sum || sum + left[at][1] <= share) {
      sum += left[at][1];
      set.push(left.splice(at, 1)[0][0]);
    } else at++;
  }
  sets.push(set);
}
const matches = (name, set) => set.some((one) => name.includes(one));
let seen = 0;
const lines = [...sets, []].map((set, index) => {
  const before = sets.slice(0, index).flat();
  seen += names.filter(
    (name) => (set.length ? matches(name, set) : true) && !matches(name, before),
  ).length;
  const skipped = apart ? [...before, apart] : before;
  return [...set, ...skipped.flatMap((one) => ['--skip', one])].join(' ');
});
if (seen !== names.length) throw new Error(`${seen} of ${names.length} tests would run`);
if (apart) lines.push(apart);
console.log(lines.join('\n'));
