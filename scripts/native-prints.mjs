// Writes the model lines' prints as the native window draws them (native/assets/prints/<line>.svg),
// from 1.x's own (ModelIcon.svelte) in the colors the sheet gives them (--art-<line>-<shade>), which
// no theme changes.
//
//   node scripts/native-prints.mjs          Write them again, after a print changed.
//   node scripts/native-prints.mjs --check  Fail when they are not 1.x's.
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { compile } from 'svelte/compiler';
import { render } from 'svelte/server';

const root = resolve(fileURLToPath(import.meta.url), '../..');
const folder = join(root, 'native/assets/prints');
const lines = /export type ModelLine =([^;]*);/
  .exec(readFileSync(join(root, 'src/lib/model-marks.ts'), 'utf8'))[1]
  .match(/[a-z]+/g);

/** The component, whose module has to lie where its imports are found. */
async function component() {
  const source = readFileSync(join(root, 'src/lib/components/ModelIcon.svelte'), 'utf8');
  const { js } = compile(source, { generate: 'server', filename: 'ModelIcon.svelte' });
  const place = join(root, 'node_modules/.native-prints.mjs');
  writeFileSync(place, js.code);
  try {
    return (await import(pathToFileURL(place).href)).default;
  } finally {
    rmSync(place);
  }
}

const print = await component();
const sheet = readFileSync(join(root, 'src/lib/theme.css'), 'utf8');
const color = (line, shade) => {
  const found = new RegExp(`--art-${line}-${shade}:\\s*(#[0-9a-f]{6});`).exec(sheet);
  if (!found) throw new Error(`The sheet has no --art-${line}-${shade}.`);
  return found[1];
};
const drawings = new Map();
for (const line of lines) {
  const { body } = render(print, { props: { line } });
  const shapes = body
    .replaceAll(/<!--.*?-->/gs, '')
    .match(/<(?:rect|circle|path|line|polygon) [^>]*>/g);
  const drawn = shapes.map((shape) => {
    const [named, kind, shade] = / class="([kl])(\d)[^"]*"/.exec(shape);
    const own = color(line, shade);
    // The class says only the color, and that of a line how its ends are.
    const drawn =
      kind === 'k' ? ` fill="${own}"` : ` fill="none" stroke="${own}" stroke-linecap="round"`;
    return `  ${shape.replace(named, drawn).replace(/\s*\/?>$/, '/>')}\n`;
  });
  drawings.set(
    `${line}.svg`,
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">\n${drawn.join('')}</svg>\n`,
  );
}

const read = (name) => readFileSync(join(folder, name), 'utf8').replaceAll('\r\n', '\n');
if (process.argv.includes('--check')) {
  const kept = readdirSync(folder);
  const wrong = [...drawings].filter(([name, text]) => !kept.includes(name) || read(name) !== text);
  const extra = kept.filter((name) => !drawings.has(name));
  if (wrong.length || extra.length) {
    console.error(`Run node scripts/native-prints.mjs: ${[...wrong.map(([n]) => n), ...extra]}`);
    process.exitCode = 1;
  }
} else {
  rmSync(folder, { recursive: true, force: true });
  mkdirSync(folder, { recursive: true });
  for (const [name, text] of drawings) writeFileSync(join(folder, name), text);
  console.log(`${drawings.size} prints`);
}
