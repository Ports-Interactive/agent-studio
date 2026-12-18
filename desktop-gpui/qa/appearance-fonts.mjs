// Extract the same Latin Fontsource assets used by 1.x for GPUI's native
// font loaders. No network calls, font renaming or changes to font tables.
// npm ci, then npm install --prefix artifacts/appearance/fonts --no-save --ignore-scripts wawoff2@2.0.1
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';

const root = fileURLToPath(new URL('../../', import.meta.url));
const out = join(root, 'desktop-gpui/assets/fonts');
const require = createRequire(new URL('../../artifacts/appearance/fonts/package.json', import.meta.url));
const { decompress } = require('wawoff2');
const write = process.argv.includes('--write');
if (write) mkdirSync(out, { recursive: true });

function save(name, bytes) {
  const path = join(out, name);
  if (write) writeFileSync(path, bytes);
  else assert(readFileSync(path).equals(bytes), name + ' differs from installed Fontsource');
}

for (const family of [
  'inter',
  'atkinson-hyperlegible-next',
  'source-serif-4',
  'opendyslexic',
  'jetbrains-mono',
  'fira-code',
]) {
  const variable = family !== 'opendyslexic';
  const pkg = join(root, 'node_modules', variable ? '@fontsource-variable' : '@fontsource', family);
  save(family + '-OFL.txt', readFileSync(join(pkg, 'LICENSE')));
  for (const weight of variable ? ['wght'] : ['400', '700']) {
    for (const style of family === 'fira-code' ? ['normal'] : ['normal', 'italic']) {
      const key = [family, 'latin', weight, style].join('-');
      const source = readFileSync(join(pkg, 'files', key + '.woff2'));
      const bytes = Buffer.from(await decompress(source));
      const format = bytes.readUInt32BE(0);
      assert(format === 65536 || format === 0x4f54544f);
      const suffix = (weight === '700' ? '-bold' : '') + (style === 'italic' ? '-italic' : '');
      const file = family + suffix + (format === 65536 ? '.ttf' : '.otf');
      save(file, bytes);
      console.log(file, bytes.length);
    }
  }
}
