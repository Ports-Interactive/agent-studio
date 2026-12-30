// Every exception to the owner's rules of a good interface in the native window: its rule, its reason, and where it is
// written. They stand on the elements they are of (native/markup/src/rules.rs), and the tests that hold the rules fail
// on one that has no reason or is needed no more (native/src/rules).
//
//   node scripts/native-exceptions.mjs                      all of them
//   node scripts/native-exceptions.mjs --since origin/2.0   those this checkout brings, which wait for the owner's word
//   node scripts/native-exceptions.mjs --json               as data
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { join, relative } from 'node:path';
import process from 'node:process';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const folders = ['native/src', 'native/markup/src'];
const rulesFile = 'native/markup/src/rules.rs';

/** The rules by what writes an exception to each: `may_move` is "Everything else stays where it is". */
export function rulesOf(text) {
  const rules = {};
  for (const [, may, name] of text.matchAll(/^\s*[A-Z]\w+ (may_\w+) "([^"]+)",/gm)) rules[may] = name;
  return rules;
}

/** Every exception `text` writes, with its line. One without a reason in place has none here. */
export function exceptionsOf(text, file, rules) {
  const found = [];
  const lines = text.split('\n');
  for (const own of text.matchAll(/\.(may_\w+)\(\s*(?:"((?:[^"\\]|\\[\s\S])*)")?/g)) {
    const [, may, why] = own;
    if (!(may in rules)) continue;
    const at = text.slice(0, own.index).split('\n').length;
    // What a comment shows is an example.
    if (/^\s*\/\//.test(lines[at - 1])) continue;
    const reason = why?.replace(/\\\r?\n\s*/g, '').replace(/\\(.)/g, '$1');
    found.push({ rule: rules[may], may, why: reason ?? '', file, line: at });
  }
  return found;
}

function files(folder) {
  return readdirSync(folder, { withFileTypes: true }).flatMap((own) => {
    const path = join(folder, own.name);
    if (own.isDirectory()) return files(path);
    return own.name.endsWith('.rs') ? [path] : [];
  });
}

/** All there are in this checkout. */
export function exceptions() {
  const rules = rulesOf(readFileSync(join(root, rulesFile), 'utf8'));
  return folders
    .flatMap((folder) => files(join(root, folder)))
    .map((path) => [relative(root, path).replaceAll('\\', '/'), path])
    // Tests write none of their own.
    .filter(([name]) => name !== rulesFile && !name.startsWith('native/src/rules/') && !/tests(\.rs|\/)/.test(name))
    .flatMap(([name, path]) => exceptionsOf(readFileSync(path, 'utf8').replaceAll('\r\n', '\n'), name, rules));
}

/** Those of them `since` had not, whatever line they stand at now. */
function broughtSince(since, all) {
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  const rules = rulesOf(readFileSync(join(root, rulesFile), 'utf8'));
  const known = new Map();
  return all.filter((own) => {
    if (!known.has(own.file)) {
      let before = '';
      try {
        before = git('show', `${since}:${own.file}`).replaceAll('\r\n', '\n');
      } catch {
        // The file is new.
      }
      known.set(own.file, exceptionsOf(before, own.file, rules));
    }
    const before = known.get(own.file);
    const at = before.findIndex((one) => one.may === own.may && one.why === own.why);
    if (at < 0) return true;
    before.splice(at, 1);
    return false;
  });
}

function main() {
  const args = process.argv.slice(2);
  const since = args.includes('--since') ? args[args.indexOf('--since') + 1] : null;
  let all = exceptions();
  if (since) all = broughtSince(since, all);
  if (args.includes('--json')) {
    console.log(JSON.stringify(all, null, 2));
    return;
  }
  if (!all.length) console.log(since ? `No exception that ${since} has not.` : 'No exception.');
  for (const rule of new Set(all.map((own) => own.rule))) {
    console.log(`${rule}`);
    for (const own of all.filter((one) => one.rule === rule)) console.log(`  ${own.why || 'NO REASON'}\n    ${own.file}:${own.line}`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
