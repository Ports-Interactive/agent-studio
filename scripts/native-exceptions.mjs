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

/** @typedef {{ rule: string, may: string, why: string, file: string, line: number, element: string }} Exception */

/**
 * The rules by what writes an exception to each: `may_move` is "Everything else stays where it is".
 * @param {string} text
 */
export function rulesOf(text) {
  /** @type {Record<string, string>} */
  const rules = {};
  for (const [, may, name] of text.matchAll(/^\s*[A-Z]\w+ (may_\w+) "([^"]+)",/gm))
    rules[may] = name;
  return rules;
}

/**
 * The text of the string literal Rust reads at `at` in `text`, and where that ends, or none where there is no literal.
 * @param {string} text
 * @param {number} at
 */
function literal(text, at) {
  const raw = /^b?r(#*)"/.exec(text.slice(at, at + 40));
  if (raw) {
    const from = at + raw[0].length;
    const end = text.indexOf(`"${raw[1]}`, from);
    if (end < 0) return null;
    return { says: text.slice(from, end), end: end + 1 + raw[1].length };
  }
  if (text[at] !== '"') return null;
  /** @type {Record<string, string>} */
  const short = { n: '\n', r: '\r', t: '\t', 0: '\0', '\\': '\\', '"': '"', "'": "'" };
  let says = '';
  let i = at + 1;
  while (i < text.length && text[i] !== '"') {
    if (text[i] !== '\\') {
      says += text[i++];
      continue;
    }
    const own = /^\\(?:x([0-7][\da-fA-F])|u\{([\da-fA-F_]+)\}|\r?\n\s*|([\s\S]))/.exec(
      text.slice(i, i + 200),
    );
    if (!own) return null;
    if (own[1] ?? own[2])
      says += String.fromCodePoint(parseInt((own[1] ?? own[2]).replaceAll('_', ''), 16));
    else if (own[3]) says += short[own[3]] ?? own[3];
    i += own[0].length;
  }
  return { says, end: i + 1 };
}

/**
 * Where each bracket of `text` that closes was opened, and which of it is code rather than a string or a comment.
 * @param {string} text
 */
function brackets(text) {
  /** @type {Map<number, number>} */
  const opened = new Map();
  const code = new Uint8Array(text.length);
  /** @type {number[]} */
  const open = [];
  const aside = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|'(?:[^'\\\n]|\\[^\n]{1,10}?)'/y;
  for (let i = 0; i < text.length;) {
    aside.lastIndex = i;
    const own = "/'".includes(text[i]) ? aside.exec(text) : null;
    const begins = text[i] === '"' || ('br'.includes(text[i]) && !/\w/.test(text[i - 1] ?? ''));
    const string = begins ? literal(text, i) : null;
    if (own || string) {
      i = own ? i + own[0].length : (string?.end ?? i);
      continue;
    }
    code[i] = 1;
    if ('([{'.includes(text[i])) open.push(i);
    else if (')]}'.includes(text[i])) opened.set(i, open.pop() ?? 0);
    i++;
  }
  return { opened, code };
}

/**
 * The key that is given in the calls after the one whose bracket opens at `from`, or none.
 * @param {string} text
 * @param {number} from
 * @param {Map<number, number>} opened
 */
function keyAfter(text, from, opened) {
  const closed = new Map([...opened].map(([closes, opens]) => [opens, closes]));
  for (let end = closed.get(from); end !== undefined;) {
    const next = /^\s*\.\s*(\w+)\s*\(/.exec(text.slice(end + 1, end + 400));
    if (!next) return null;
    const opens = end + next[0].length;
    end = closed.get(opens);
    if (next[1] === 'key')
      return text
        .slice(opens + 1, end)
        .replace(/\s+/g, ' ')
        .trim();
  }
  return null;
}

/**
 * What the call at `at`, the dot before its name, is made on: how its element is written, with its key, wherever in the
 * chain that is given.
 * @param {string} text
 * @param {number} at
 * @param {Map<number, number>} opened
 */
function elementOf(text, at, opened) {
  const back = (/** @type {number} */ i) => {
    while (i > 0 && /\s/.test(text[i - 1])) i--;
    return i;
  };
  let end = at;
  let key = keyAfter(text, text.indexOf('(', at), opened);
  for (let i = back(at); i > 0;) {
    const closes = i - 1;
    let from = opened.get(closes) ?? i;
    while (from > 0 && /[\w:!]/.test(text[from - 1])) from--;
    const before = back(from);
    if (text[before - 1] === '.') {
      const called = text.slice(from, opened.get(closes) ?? from).trim();
      if (called === 'key')
        key ??= text
          .slice((opened.get(closes) ?? 0) + 1, closes)
          .replace(/\s+/g, ' ')
          .trim();
      end = before - 1;
      i = back(end);
      continue;
    }
    const head = text.slice(from, end).replace(/\s+/g, ' ').trim();
    // One by a name of its own is what that was made as.
    const made = /^\w+$/.test(head)
      ? [...text.slice(0, from).matchAll(new RegExp(`let (?:mut )?${head} = ([^;\\n]+)`, 'g'))]
          .pop()?.[1]
          .trim()
      : null;
    return [made ? `${head} = ${made}` : head, key && `key ${key}`].filter(Boolean).join(', ');
  }
  return '';
}

/**
 * Every exception `text` writes: its rule, its reason as Rust reads it, the element it is written on, and its line. One
 * without a reason in place has none here.
 * @param {string} text
 * @param {string} file
 * @param {Record<string, string>} rules
 */
export function exceptionsOf(text, file, rules) {
  /** @type {Exception[]} */
  const found = [];
  if (!/\.\s*may_/.test(text)) return found;
  const { opened, code } = brackets(text);
  for (const own of text.matchAll(/\.\s*(may_\w+)\s*\(\s*/g)) {
    const may = own[1];
    // What a comment or a text shows is an example.
    if (!(may in rules) || !code[own.index]) continue;
    const line = text.slice(0, own.index + own[0].indexOf(may)).split('\n').length;
    const why = literal(text, own.index + own[0].length)?.says ?? '';
    found.push({
      rule: rules[may],
      may,
      why,
      file,
      line,
      element: elementOf(text, own.index, opened),
    });
  }
  return found;
}

/**
 * @param {string} folder
 * @returns {string[]}
 */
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
  return (
    folders
      .flatMap((folder) => files(join(root, folder)))
      .map((path) => [relative(root, path).replaceAll('\\', '/'), path])
      // Tests write none of their own.
      .filter(
        ([name]) =>
          name !== rulesFile &&
          !name.startsWith('native/src/rules/') &&
          !/tests(\.rs|\/)/.test(name),
      )
      .flatMap(([name, path]) =>
        exceptionsOf(readFileSync(path, 'utf8').replaceAll('\r\n', '\n'), name, rules),
      )
  );
}

/**
 * Those of them `since` had not on the same element of the same file, whatever line they stand at now.
 * @param {string} since
 * @param {Exception[]} all
 */
function broughtSince(since, all) {
  const git = (/** @type {string[]} */ ...args) =>
    execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  const rules = rulesOf(readFileSync(join(root, rulesFile), 'utf8'));
  /** @type {Map<string, Exception[]>} */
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
    const before = known.get(own.file) ?? [];
    const at = before.findIndex(
      (one) => one.may === own.may && one.why === own.why && one.element === own.element,
    );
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
    for (const own of all.filter((one) => one.rule === rule)) {
      console.log(
        `  ${own.why.trim() || 'NO REASON'}\n    ${own.element}\n    ${own.file}:${own.line}`,
      );
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
