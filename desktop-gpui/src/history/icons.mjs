// Extract the application's Git mark and Lucide glyphs missing in the history UI.
// Reuse the installed package and existing license under assets.
import * as assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
const read = (path) =>
  readFileSync(new URL(path, import.meta.url), 'utf8').replaceAll('\r\n', '\n');
const head = read('../../assets/icons/plus.svg').split('>')[0] + '>';
const additions =
  'rewind package flask-conical monitor-play container text-search file-pen notebook-pen component file-cog file-terminal file-spreadsheet file-archive file-lock film link sparkles users package-search camera activity columns-2 wrench fold-vertical corner-down-right external-link panel-right-open image-off file-code-corner sheet'.split(
    ' ',
  );
for (const name of additions) {
  const file = read('../../../node_modules/@lucide/svelte/dist/icons/' + name + '.svelte');
  const { node } = JSON.parse(file.match(/const iconData = (.+);/)[1]);
  const svg =
    head +
    node
      .map(
        ([tag, props]) =>
          '<' +
          tag +
          ' ' +
          Object.entries(props)
            .map(([key, value]) => key + '="' + value + '"')
            .join(' ') +
          '/>',
      )
      .join('') +
    '</svg>\n';
  const path = '../../assets/icons/' + name + '.svg';
  if (process.argv.includes('--write')) writeFileSync(new URL(path, import.meta.url), svg);
  else assert.equal(read(path), svg, name);
}
const git = read('../../../src/lib/components/GitIcon.svelte').split('<path');
const name = '../../assets/icons/git-icon.svg';
const svg =
  head +
  '<path' +
  git.slice(1).join('<path').trimEnd().replaceAll(/\s+/g, ' ').replaceAll('currentColor', 'white') +
  '\n';
if (process.argv.includes('--write')) writeFileSync(new URL(name, import.meta.url), svg);
else assert.equal(read(name), svg);
const source = read('../../../src/lib/components/ToolIcon.svelte');
const rust = read('icons.rs');
let count = 0;
for (const [, key, glyph] of source.matchAll(/^    (\w+): (\w+),$/gm)) {
  const icon =
    glyph === 'Trash2' ? 'trash' : glyph.replace(/([a-z])([A-Z0-9])/g, '$1-$2').toLowerCase();
  assert.ok(rust.includes('"' + key + '" => "' + icon + '"'), key);
  assert.ok(read('../../assets/icons/' + icon + '.svg').startsWith('<svg'), icon);
  count++;
}
assert.ok(count > 0);
console.log('Verified', count, 'tool icon mappings and', additions.length + 1, 'glyphs.');
