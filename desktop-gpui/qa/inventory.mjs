// Index the unchanged product on disk. Read test declarations without running their bodies.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import ts from 'typescript';
import { coverage } from './command-coverage.mjs';

process.chdir(fileURLToPath(new URL('../../', import.meta.url)));
const files = execFileSync(
  'git',
  ['ls-files', 'src', 'tests', 'src-tauri/src', 'relay', 'scripts'],
  { encoding: 'utf8' },
)
  .trim()
  .split(/\r?\n/);
const read = (f) => readFileSync(f, 'utf8').replaceAll('\r\n', '\n');
const ledger = read('desktop-gpui/FEATURE-PARITY.md');
const rows = [
  ...ledger.matchAll(/^\| ([A-H]\d+) \| (.+?) \| (.+?) \| (.+?) \| (.+?) \| (.+?) \|$/gm),
];
assert(rows.length > 100);
const states = new Map();
const named = new Map();
for (const [, id, , , specs, state, proof] of rows) {
  assert.match(state, /^(Pending|In progress|Implemented|Tested|Visually verified|Blocked)$/);
  if (state !== 'Pending') assert.notEqual(proof, '—', id);
  states.set(state, (states.get(state) ?? 0) + 1);
  for (const spec of specs.split(', ')) named.set(spec, [...(named.get(spec) ?? []), id]);
}
assert.equal(rows.length, new Set(rows.map((r) => r[1])).size);
const groups = [
  ['Browser scenarios', (f) => f.endsWith('.spec.ts')],
  ['Unit and integration scenarios', (f) => f.endsWith('.test.ts')],
  ['Native and integration drivers', (f) => f.endsWith('smoke.mjs')],
  ['GPUI reference surfaces in Svelte', (f) => f.endsWith('.svelte')],
  ['Native services and providers', (f) => f.endsWith('.rs')],
  ['Relay routes and stores', (f) => f.startsWith('relay/') && f.endsWith('.ts')],
];
const lines = [
  '# Reference trace index',
  '',
  'Generated with `node desktop-gpui/qa/inventory.mjs`. The [ledger](FEATURE-PARITY.md) owns status. Links jump to actual source, including parameterized checks. Counts refer to declarations, not successful runs. Drivers are indexed only. Some exercise live services and must never be run as a batch.',
  '',
];
const commands = read('src-tauri/src/lib.rs')
  .split('tauri::generate_handler![')[1]
  .split(']')[0]
  .split(',')
  .map((s) => s.trim())
  .filter(Boolean);
const events = [
  ...read('src/lib/domain.ts')
    .split('export type RunEvent =')[1]
    .split(';')[0]
    .matchAll(/'([a-z]+)'/g),
].map((m) => m[1]);
const code = (e) => '`' + e + '`';
const list = (a) => a.map(code).join(', ');
lines.push(
  '## Wire inventory',
  '',
  'The [command registry](../src-tauri/src/lib.rs#L2600) exposes ' +
    commands.length +
    ' commands. Each host action must be routed, replaced by a platform equivalent, or accounted for in the ledger.',
  '',
  '[Trace all host commands](#host-command-coverage)',
  '',
  'The [RunEvent union](../src/lib/domain.ts#L499) has ' +
    events.length +
    ' variants handled by [activity](../src/lib/activity.ts), the page and [transport](../src/lib/transport.ts).',
  '',
  list(events),
  '',
);
const link = (f, name, line) => '[' + name + '](../' + f + (line ? '#L' + line : '') + ')';
for (const [title, matches] of groups) {
  const found = files.filter(matches);
  lines.push('## ' + title + ' (' + found.length + ')', '');
  for (const f of found) {
    const body = read(f);
    const base = f
      .split('/')
      .at(-1)
      .replace(/\.(spec|test)\.ts$|(-native)?-smoke.mjs$|\.rs$|\.svelte$|\.ts$/, '');
    const ids = named.get(base)?.join(', ') ?? '';
    const labels = [];
    if (/\.(spec|test)\.ts$/.test(f)) {
      const root = ts.createSourceFile(f, body, ts.ScriptTarget.Latest, true);
      function visit(n) {
        if (
          ts.isCallExpression(n) &&
          n.arguments.length > 1 &&
          /^(test|it)(\.|$)/.test(n.expression.getText(root)) &&
          !/^(test|it)\.(describe|use|before|after|step|skip\()/.test(n.expression.getText(root))
        ) {
          const arg = n.arguments[0];
          if (ts.isStringLiteralLike(arg) || ts.isTemplateExpression(arg)) {
            const label = arg
              .getText(root)
              .slice(1, -1)
              .replace(/\s+/g, ' ')
              .replace(/[<>\[\]_`*]/g, (c) => '\\' + c);
            labels.push(
              '  - ' +
                link(f, label, root.getLineAndCharacterOfPosition(n.getStart(root)).line + 1),
            );
          }
        }
        ts.forEachChild(n, visit);
      }
      visit(root);
    }
    const rust = f.endsWith('.rs') ? [...body.matchAll(/#\[(?:tokio::)?test(?:\(|\])/g)].length : 0;
    lines.push(
      '- ' +
        link(f, f, null) +
        (ids ? ' · ' + ids : '') +
        (rust ? ' · ' + rust + ' test declarations' : ''),
      ...labels,
    );
  }
  console.log(title, found.length);
  lines.push('');
}
lines.push(...coverage(commands, rows), '');
const rendered = lines.join('\n');
if (process.argv.includes('--check')) {
  assert.equal(read('desktop-gpui/REFERENCE.md'), rendered, 'Regenerate desktop-gpui/REFERENCE.md');
} else writeFileSync('desktop-gpui/REFERENCE.md', rendered);
console.log(
  rows.length,
  'items',
  Object.fromEntries(states),
  commands.length,
  'commands',
  events.length,
  'events',
);
console.log(
  'Browser specs needing explicit links',
  files.filter((f) => f.endsWith('.spec.ts') && !named.has(f.split('/').at(-1).split('.')[0])),
);
