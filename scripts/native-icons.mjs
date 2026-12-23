// Writes the icons the native window draws (native/assets/icons) from the Lucide release 1.x uses:
// every icon its components import, so both versions draw the same shapes, and those of what the
// browser drew for 1.x.
//
//   node scripts/native-icons.mjs          Write them again, after 1.x imports another or Lucide moves.
//   node scripts/native-icons.mjs --check  Fail when they are not what 1.x imports now.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(fileURLToPath(import.meta.url), '../..');
const lucide = join(root, 'node_modules/@lucide/svelte/dist');
const folder = join(root, 'native/assets/icons');

/** The names a module imports from Lucide, without the types and the names given them here. */
export function imported(text) {
  const names = [];
  for (const [, list] of text.matchAll(
    /import\s*(?!type\b)\{([^}]*)\}\s*from\s*'@lucide\/svelte'/g,
  ))
    for (const each of list.split(',')) {
      const name = each.trim().split(/\s+as\s+/)[0];
      if (name && !name.startsWith('type ')) names.push(name);
    }
  return names;
}

/** The menu of a text field was the browser's (native/src/ui/field_menu.rs). */
const own = ['BookPlus', 'ClipboardPaste', 'SpellCheck', 'TextSelect'];

const sources = readdirSync(join(root, 'src'), { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile() && /\.(svelte|ts)$/.test(entry.name))
  .map((entry) => readFileSync(join(entry.parentPath, entry.name), 'utf8'));
const names = [...new Set([...sources.flatMap(imported), ...own])].sort();

/** Each exported name's file, aliases included. */
const files = new Map();
for (const list of ['icons/index.js', 'aliases/aliases.js', 'aliases/index.js']) {
  let text;
  try {
    text = readFileSync(join(lucide, list), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
  } catch {
    continue;
  }
  for (const [, exported, file] of text.matchAll(
    /export\s*\{([^}]*)\}\s*from '(?:\.\.\/icons|\.)\/([a-z0-9-]+)\.(?:js|svelte)'/g,
  ))
    for (const each of exported.split(','))
      files.set(each.trim().replace(/^default as\s+/, ''), file);
}

/** The file an icon under an earlier name is drawn from. */
function current(file) {
  if (existsSync(join(lucide, 'icons', `${file}.svelte`))) return file;
  const text = readFileSync(join(lucide, 'icons', `${file}.js`), 'utf8');
  const next = /from ['"]\.\/([a-z0-9-]+)\.(?:js|svelte)['"]/.exec(text)?.[1];
  if (!next || next === file) throw new Error(`${file} names no icon.`);
  return current(next);
}

const attributes = (values) =>
  Object.entries(values)
    .map(([name, value]) => ` ${name}="${String(value).replaceAll('"', '&quot;')}"`)
    .join('');
function drawn(file) {
  const text = readFileSync(join(lucide, 'icons', `${file}.svelte`), 'utf8');
  const data = /const iconData = (\{.*\});/.exec(text)?.[1];
  if (!data) throw new Error(`${file} holds no icon.`);
  const { node, size } = JSON.parse(data);
  const shapes = node.map(([tag, values]) => `<${tag}${attributes(values)}/>`).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${shapes}</svg>\n`;
}

const icons = new Map();
for (const name of names) {
  const file = files.get(name);
  if (!file) {
    // Imported beside the icons, such as the component that draws one from data.
    console.warn(`${name} is no icon.`);
    continue;
  }
  icons.set(`${current(file)}.svg`, drawn(current(file)));
}
const { version } = JSON.parse(readFileSync(join(lucide, '../package.json'), 'utf8'));
icons.set('LICENSE', readFileSync(join(lucide, '../LICENSE'), 'utf8'));

const read = (name) => readFileSync(join(folder, name), 'utf8').replaceAll('\r\n', '\n');
if (process.argv.includes('--check')) {
  const kept = readdirSync(folder);
  const wrong = [...icons].filter(
    ([name, text]) => !kept.includes(name) || read(name) !== text.replaceAll('\r\n', '\n'),
  );
  const extra = kept.filter((name) => !icons.has(name));
  if (wrong.length || extra.length) {
    console.error(`Run node scripts/native-icons.mjs: ${[...wrong.map(([n]) => n), ...extra]}`);
    process.exitCode = 1;
  }
} else {
  rmSync(folder, { recursive: true, force: true });
  mkdirSync(folder, { recursive: true });
  for (const [name, text] of icons) writeFileSync(join(folder, name), text);
  console.log(`${icons.size - 1} icons of Lucide ${version}`);
}
