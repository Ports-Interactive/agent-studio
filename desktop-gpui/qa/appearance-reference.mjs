// Compile the authoritative CSS colors and editor palettes into a portable
// data file. Fingerprint every resolved color independently through the 1.x
// implementation, including custom colors with challenging contrast.
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';

registerHooks({
  resolve(specifier, context, next) {
    if (specifier === './colors' && context.parentURL?.endsWith('/themes.ts'))
      return next('./colors.ts', context);
    return next(specifier, context);
  },
});
const { presets, accents, lookOf, mainColors, otherColors } = await import('../../src/lib/themes.ts');

const css = readFileSync(new URL('../../src/lib/theme.css', import.meta.url), 'utf8');
const [graphite, paper] = css.split(":root[data-theme='light']");
function colors(text) {
  return Object.fromEntries(
    [...text.matchAll(/^\s*--([a-z0-9-]+):\s*(#[0-9a-f]{6}|rgb\([^)]+\)|var\(--(?:border|text|surface-2)\));/gm)]
      .map(([, key, value]) => [key, value]),
  );
}
function packed(value) {
  if (value.startsWith('#')) return value.slice(1) + 'ff';
  const match = value.match(/^rgb\((\d+) (\d+) (\d+) \/ ([\d.]+)\)$/);
  assert(match, value);
  const [, r, g, b, a] = match;
  return [r, g, b, Math.round(a * 255)].map(n => Number(n).toString(16).padStart(2, '0')).join('');
}
const dark = colors(graphite);
const light = colors(paper);
const asset = { dark, light, presets, accents };
const hashes = {};

function check(theme) {
  const { base, tokens, shown } = lookOf(theme);
  const entries = { ...dark, ...(base === 'light' ? light : {}) };
  for (const [key, value] of Object.entries(tokens)) {
    assert(Object.hasOwn(entries, key.slice(2)), key);
    entries[key.slice(2)] = value;
  }
  const resolve = (value) => value.startsWith('var(') ? resolve(entries[value.slice(6, -1)]) : packed(value);
  const lines = (colors) => Object.keys(colors).sort().map(key => key + '=' + resolve(colors[key]) + '\n').join('');
  const normalized = base + '\n' + lines(entries) + lines(shown);
  let hash = 0xcbf29ce484222325n;
  for (const b of Buffer.from(normalized))
    hash = BigInt.asUintN(64, (hash ^ BigInt(b)) * 0x100000001b3n);
  hashes[theme.id] = hash.toString(16).padStart(16, '0');
}

for (const theme of presets) {
  check(theme);
  for (const contrast of [-1, 1])
    check({ ...theme, id: theme.id + '/' + contrast, contrast });
}
for (const color of ['#000000', '#ffffff', '#333333', '#777777', '#ff2600', '#8fbdf0', '#82c49a']) {
  const colors = Object.fromEntries([...mainColors, ...otherColors].map(key => [key, color]));
  check({ id: color, mode: 'dark', name: 'Test', colors });
}
function save(path, object) {
  const file = new URL(path, import.meta.url);
  const text = JSON.stringify(object, null, 2) + '\n';
  if (process.argv.includes('--write')) writeFileSync(file, text);
  else assert.equal(readFileSync(file, 'utf8').replaceAll('\r\n','\n'), text, path + ' needs --write');
}
save('../assets/appearance.json', asset);
save('appearance-golden.json', hashes);
console.log(Object.keys(dark).length, 'semantic colors,', presets.length, 'themes,', Object.keys(hashes).length, '1.x references.');
