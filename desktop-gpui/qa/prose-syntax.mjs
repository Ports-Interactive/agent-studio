// Keep the Rust scanner's vocabulary and aliases in lockstep with the exact
// highlight.js installation that drives the Svelte client. A native or PWA
// build needs neither Node nor a JS language runtime.
import { createRequire } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import assert from 'node:assert/strict';

const load = createRequire(import.meta.url);
const hl = load('highlight.js/lib/common');
hl.registerLanguage('powershell', load('highlight.js/lib/languages/powershell'));
const packageDir = dirname(load.resolve('highlight.js/package.json'));
const labels = new Set();
function words(grammar, ...groups) {
  const bag = new Set();
  for (const group of groups) {
    const text = grammar.keywords?.[group];
    if (!text) continue;
    for (const value of (Array.isArray(text) ? text.join(' ') : text).split(/\s+/)) {
      const word = value.replace(/\|\d+$/, '');
      if (word) bag.add(grammar.case_insensitive ? word.toLowerCase() : word);
    }
  }
  return [...bag].sort().join(' ') || '-';
}
const lines = [];
for (const name of hl.listLanguages().sort()) {
  const grammar = hl.getLanguage(name);
  const names = [name, ...(grammar.aliases || [])];
  for (const label of names) {
    assert.equal(hl.getLanguage(label), grammar);
    assert(!labels.has(label), label);
    labels.add(label);
  }
  lines.push(
    [
      names.join(' '),
      grammar.case_insensitive ? 'i' : 's',
      words(grammar, 'keyword', 'literal'),
      words(grammar, 'type', 'built_in', '_type_hints'),
      words(grammar, 'variable.language', 'variable.constant'),
    ].join('\t'),
  );
}
function check(name, value) {
  const path = new URL('../src/prose/' + name, import.meta.url);
  if (process.argv.includes('--write')) writeFileSync(path, value);
  assert.equal(readFileSync(path, 'utf8').replaceAll('\r\n', '\n'), value);
}
check('languages.tsv', lines.join('\n') + '\n');
check(
  'HIGHLIGHT-LICENSE',
  readFileSync(join(packageDir, 'LICENSE'), 'utf8').replaceAll('\r\n', '\n').trimEnd() + '\n',
);
console.log(lines.length + ' languages, ' + labels.size + ' labels verified.');
