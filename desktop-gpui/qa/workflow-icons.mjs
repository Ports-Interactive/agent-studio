// The same Lucide glyphs as WorkflowIcon.svelte, including every trigger.
// Reuse the installed package and existing license under assets.
import * as assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
const read = (path) =>
  readFileSync(new URL(path, import.meta.url), 'utf8').replaceAll('\r\n', '\n');
const head = read('../assets/icons/plus.svg').split('>')[0] + '>';
const additions =
  'arrow-left-right braces brain-circuit database flag hourglass list-todo merge radar repeat circle-check-big messages-square webhook waypoints sticky-note square-arrow-out-up-right target git-pull-request scan route calendar-days notebook-text circle-pause circle-play rotate-ccw-clock server'.split(
    ' ',
  );
for (const name of additions) {
  const file = read('../../node_modules/@lucide/svelte/dist/icons/' + name + '.svelte');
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
  const path = '../assets/icons/' + name + '.svg';
  if (process.argv.includes('--write')) writeFileSync(new URL(path, import.meta.url), svg);
  else assert.equal(read(path), svg, name);
}
console.log('Verified', additions.length, 'workflow icons.');
