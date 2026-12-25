// Sets what the window laid out (native/markup/examples/shoot.rs) beside what Edge did with the same
// elements and sheets (dump.mjs), and tells of the first that lies elsewhere in each branch: what is
// in one that is off is off with it.
//
//   node native/pictures/mock/compare.mjs <folder> [place,…|all] [--by 0.75] [--most 25] [--pictures]
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import process from 'node:process';

const args = process.argv.slice(2);
const option = (name, otherwise) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? otherwise : Number(args.splice(at, 2)[1]);
};
const flag = (name) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 && !!args.splice(at, 1);
};
const by = option('by', 0.75), most = option('most', 25), sums = flag('sums'), pictures = flag('pictures');
const [folder, only = 'all'] = args;
const files = (await readdir(folder)).filter((name) => name.endsWith('.native.json')).map((name) => name.slice(0, -12));
const places = only === 'all' ? files : only.split(',');

const named = (e) => `${e.t}${(e.c ?? []).map((one) => `.${one}`).join('')}`;
const round = (box) => box.map((v) => Math.round(v * 100) / 100).join(' ');
const words = (e) => (e.k ?? []).map((one) => one.x ?? words(one)).join('').replace(/\s+/g, ' ').trim();

let allOff = 0, allSeen = 0;
const causes = new Map();
for (const place of places) {
  const page = JSON.parse(await readFile(join(folder, `${place}.json`)));
  const own = JSON.parse(await readFile(join(folder, `${place}.native.json`)));
  let number = 0;
  const off = [];
  let seen = 0;
  // Each element with its box here and there, in the order both count them.
  const walk = (e, path, around) => {
    const at = number++;
    const box = own.places[at];
    const label = [...path, named(e)];
    // An empty box in a line of text is nothing, and what wraps a line by itself no box.
    const none = !e.r[2] && !(e.k ?? []).length;
    const shows = !none && (e.r[2] > 0 || e.r[3] > 0);
    let differs = null;
    if (!box) {
      if (shows) differs = [null];
    } else if (!none) {
      const d = box.map((v, side) => v - e.r[side]);
      // Where it lies is told against what it stands in, how large it is by itself.
      const moved = around ? [d[0] - around.d[0], d[1] - around.d[1]] : [d[0], d[1]];
      if (Math.max(Math.abs(d[2]), Math.abs(d[3])) > by || Math.max(...moved.map(Math.abs)) > by) differs = [d, moved];
      e.d = d;
    }
    seen++;
    if (differs) {
      off.push({ at, label, e, box, d: differs[0], moved: differs[1], deep: label.length, inside: !!around?.off });
      e.off = true;
    }
    const here = { d: e.d ?? around?.d ?? [0, 0, 0, 0], off: e.off || around?.off };
    let before = null;
    for (const inside of e.k ?? []) {
      if (inside.x !== undefined) continue;
      walk(inside, label, here);
      if (inside.off && before?.off) off.at(-1).after = true;
      before = inside;
    }
  };
  walk(page.root, [], null);
  allOff += off.length;
  allSeen += seen;
  // What has nothing in it that is off explains those around it.
  const holds = (e) => (e.k ?? []).some((one) => one.off || (one.k && holds(one)));
  const first = off.filter((one) => !holds(one.e));
  console.log(`\n== ${place}: ${off.length} of ${seen} off, ${first.length} by themselves, a frame ${own.frame.toFixed(1)} ms`);
  for (const one of first) {
    const key = one.label.slice(-2).join(' > ');
    const known = causes.get(key) ?? { n: 0, places: new Set(), eg: null };
    known.n++;
    known.places.add(place);
    known.eg ??= one;
    causes.set(key, known);
  }
  if (!sums)
    for (const one of first.slice(0, most)) {
      const size = one.box ? `${round(one.box)}  not  ${round(one.e.r)}` : `nowhere, not ${round(one.e.r)}`;
      console.log(`  ${one.label.slice(-4).join(' > ')}  “${words(one.e).slice(0, 40)}”\n      ${size}`);
    }
}
console.log(`\n${allOff} of ${allSeen} elements off by more than ${by}`);
if (sums) {
  const sorted = [...causes].sort((a, b) => b[1].n - a[1].n);
  for (const [key, { n, places: at, eg }] of sorted.slice(0, most)) {
    const size = eg.box ? `${round(eg.box)}  not  ${round(eg.e.r)}` : `nowhere, not ${round(eg.e.r)}`;
    console.log(`${String(n).padStart(4)}  ${key}  (${[...at].slice(0, 4).join(' ')}${at.size > 4 ? ' …' : ''})  “${words(eg.e).slice(0, 30)}”  ${size}`);
  }
}
if (pictures) await writeFile(join(folder, 'causes.json'), JSON.stringify([...causes.keys()]));
