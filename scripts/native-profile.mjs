// Reads what native-sampler wrote (`outer;inner 12` a line): where a program spent its time.
//
//   node scripts/native-profile.mjs <file> [--in <name>] [--of <name>] [--callers <name>]
//     [--tree <depth>] [--least <percent>] [--all]
//
// Tells the functions the time was spent in themselves and with what they call, and with --tree who
// called whom. --in keeps only what ran within a function whose name has that in it, --of lists only
// those whose names have it, and --callers tells who called such a one. What waited for something to
// come is left out but with --all.
import { readFileSync } from 'node:fs';

const args = process.argv.slice(2);
const option = (name, usual) => {
  const at = args.indexOf(name);
  return at < 0 ? usual : args.splice(at, 2)[1];
};
const within = option('--in');
const of = option('--of');
const callee = option('--callers');
const depth = Number(option('--tree', 0));
const least = Number(option('--least', 1.5));
const all = args.includes('--all') && args.splice(args.indexOf('--all'), 1).length > 0;
const WAITS =
  /NtUser(GetMessage|MsgWait|PeekMessage|WaitMessage)|NtWaitFor|NtDelayExecution|ZwWaitFor/;

/** A name without what repeats in every other one. */
const short = (name) =>
  name
    .replace(/^enum2\$<(.*)>$/, '$1')
    .replaceAll('gpui_kit::', '')
    .replaceAll('agent_studio_native::', '~')
    .replaceAll('alloc::', '')
    .replaceAll('core::', '')
    .slice(0, 150);

const stacks = readFileSync(args[0], 'utf8')
  .trimEnd()
  .split('\n')
  .map((line) => {
    const end = line.lastIndexOf(' ');
    return { calls: line.slice(0, end).split(';').map(short), count: Number(line.slice(end + 1)) };
  });
const whole = stacks.reduce((sum, { count }) => sum + count, 0);
let kept = all ? stacks : stacks.filter(({ calls }) => !WAITS.test(calls.at(-1)));
if (within)
  kept = kept.flatMap(({ calls, count }) => {
    const from = calls.findIndex((name) => name.includes(within));
    return from < 0 ? [] : [{ calls: calls.slice(from), count }];
  });
const sum = kept.reduce((total, { count }) => total + count, 0);
console.log(`${whole} samples, ${sum} of them looked at (${((sum / whole) * 100).toFixed(1)}%)`);

const own = new Map();
const total = new Map();
const add = (map, name, count) => map.set(name, (map.get(name) ?? 0) + count);
for (const { calls, count } of kept) {
  add(own, calls.at(-1), count);
  for (const name of new Set(calls)) add(total, name, count);
}
const list = (title, map) => {
  console.log(`\n${title}`);
  const named = [...map].filter(([name]) => !of || name.includes(of));
  for (const [name, count] of named.sort((a, b) => b[1] - a[1]).slice(0, 60)) {
    const share = (count / sum) * 100;
    if (share >= least) console.log(`${share.toFixed(1).padStart(5)}%  ${name}`);
  }
};
if (callee) {
  // The nearest callers of its outermost call in each stack, up to eight of them.
  const callers = new Map();
  for (const { calls, count } of kept) {
    const at = calls.findIndex((name) => name.includes(callee));
    if (at >= 0)
      add(
        callers,
        calls
          .slice(Math.max(0, at - 8), at + 1)
          .reverse()
          .join('\n          < '),
        count,
      );
  }
  list(`Who calls ${callee}`, callers);
  process.exit();
}
list('In itself', own);
list('With what it calls', total);

if (depth) {
  console.log('\nWho calls whom');
  const print = (stacks, at) => {
    if (at >= depth) return;
    const next = new Map();
    for (const { calls, count } of stacks) {
      if (!calls.length) continue;
      const [name, ...rest] = calls;
      const found = next.get(name) ?? { count: 0, stacks: [] };
      found.count += count;
      found.stacks.push({ calls: rest, count });
      next.set(name, found);
    }
    for (const [name, { count, stacks }] of [...next].sort((a, b) => b[1].count - a[1].count)) {
      const share = (count / sum) * 100;
      if (share < least) continue;
      console.log(`${share.toFixed(1).padStart(5)}% ${' '.repeat(at)}${name}`);
      print(stacks, at + 1);
    }
  };
  print(kept, 0);
}
