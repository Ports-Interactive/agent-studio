// Extract the application's model prints as stand-alone, full-color assets.
// The source Svelte component has one special case, Mythos's radial lines.
import { readFileSync, writeFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const read = (path) =>
  readFileSync(new URL(path, import.meta.url), 'utf8').replaceAll('\r\n', '\n');
const { dark } = JSON.parse(read('../assets/appearance.json'));
const source = read('../../src/lib/components/ModelIcon.svelte');
const sections = source.split(/{(?:#if |:else if )line === '([a-z]+)'}|{:else}|{\/if}/);
const rays = Array.from({ length: 12 }, (_, index) => {
  const angle = (index * Math.PI) / 6;
  const at = (radius) => [32 + Math.sin(angle) * radius, 32 - Math.cos(angle) * radius];
  const [a, b, c, d] = [...at(21), ...at(28)].map((value) => Number(value.toFixed(2)));
  return (
    '<line class="l1" stroke-width="2.4" x1="' +
    a +
    '" y1="' +
    b +
    '" x2="' +
    c +
    '" y2="' +
    d +
    '" />'
  );
}).join('\n');
let count = 0;
for (let i = 1; i < sections.length - 2; i += 2) {
  const line = sections[i] ?? 'gemini';
  const content = ('<rect class="k0" width="64" height="64"/>\n' + sections[i + 1])
    .replace(/\{#each[\s\S]*?\{\/each\}/, rays)
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/class="([kl])(\d)"/g, (_, kind, n) => {
      const color = dark['art-' + line + '-' + n];
      assert(/^#[0-9a-f]{6}$/.test(color), line + ' ' + n);
      return kind === 'k'
        ? 'fill="' + color + '"'
        : 'fill="none" stroke="' + color + '" stroke-linecap="round"';
    })
    .split('\n')
    .map((s) => s.trim())
    .filter(Boolean)
    .map((s) => '  ' + s)
    .join('\n');
  assert(!/[{}]|class=/.test(content), line);
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 64 64">\n' +
    content +
    '\n</svg>\n';
  const path = '../assets/icons/model-' + line + '.svg';
  if (process.argv.includes('--write')) writeFileSync(new URL(path, import.meta.url), svg);
  else assert.equal(read(path), svg, path + ' needs --write');
  count++;
}
assert.equal(count, 17);
console.log('Verified all', count, 'model prints.');

for (const icon of ['pipette', 'trash', 'import', 'copy-plus', 'clipboard-copy',
  'list-plus', 'image', 'images', 'command', 'reply', 'pencil', 'message-square',
  'circle-alert', 'code', 'square-check', 'key-round', 'eye-off', 'smartphone',
  'wifi-off', 'share', 'map-pin', 'bookmark', 'bell-off', 'grip', 'file-plus',
  'panel-left-close', 'circle-question-mark', 'globe-lock', 'triangle', 'radio', 'circle-user',
  'git-merge', 'arrow-down-to-line', 'file-diff', 'text-cursor-input',
  'folder-plus', 'chevrons-down', 'binary']) {
  const input = read('../../node_modules/@lucide/svelte/dist/icons/' + icon + '.svelte');
  const { node } = JSON.parse(input.match(/const iconData = (.+);/)[1]);
  const head = read('../assets/icons/plus.svg').split('>')[0] + '>';
  const content = node
    .map(
      ([tag, props]) =>
        '<' +
        tag +
        ' ' +
        Object.entries(props)
          .map(([name, value]) => name + '="' + value + '"')
          .join(' ') +
        '/>',
    )
    .join('');
  const svg = head + content + '</svg>\n';
  const path = '../assets/icons/' + icon + '.svg';
  if (process.argv.includes('--write')) writeFileSync(new URL(path, import.meta.url), svg);
  else assert.equal(read(path), svg, path + ' needs --write');
}
