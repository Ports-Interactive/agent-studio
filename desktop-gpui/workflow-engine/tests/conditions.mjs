// Generate expectations directly with the existing application, using no
// agent, desktop profile or network. Both Rust targets consume these rows.
import {
  conditionHolds,
  valueAt,
  valueText,
  templatePaths,
  renderTemplate,
  loopItems,
} from '../../../src/lib/workflow-templates.ts';

const nested = '(?:'.repeat(2048) + 'a|b' + ')'.repeat(2048);
const captures = '('.repeat(512) + 'x' + ')'.repeat(512);
const wrap = (pattern) => '^' + '(?:'.repeat(768) + pattern + ')'.repeat(768) + '$';
const expressions = [
  ['Hello Hello', '^(\\w+)\\s+\\1$'],
  ['Hello hello', '^(\\w+)\\s+\\1$'],
  ['Água-Água', '^(?<name>.+)-\\k<name>$'],
  ['12:21', '^(\\d)(\\d):\\2\\1$'],
  ['item $12/rate', '(?<=\\$)\\d+(?=/rate)'],
  ['item $12/rate', '(?<!\\$)\\d{2}(?!/rate)'],
  ['8.2.1', '^(?!0)(?=\\d)(?:\\d+\\.){2}\\d+$'],
  ['中文', '^\\p{Letter}+$'],
  ['1 with space', '^\\d\\s\\w+\\s\\w+$'],
  ['🙂', '^.$'],
  ['\u2028', '^.$'],
  ['\u2029', '^.$'],
  ['\ufeff', '^\\s$'],
  ['\u0085', '^\\s$'],
  ['𝟙', '^\\d$'],
  ['ß', '^\\w$'],
  ['K', '^\\w$'],
  ['ab', '(a)?b\\1'],
  ['b', '(a)?b\\1'],
  ['a', '(?i)a'],
  ['a', '\\Aa'],
  ['a', '(?P<name>a)'],
  ['a', '('],
  ['a', 'a{3,1}'],
  ['aaa', '['],
  ['a', '(?<a>.+)\\k<b>'],
  ['AB-aB', wrap('(?<word>[A-Z]+)-\\k<word>')],
  ['[] []', wrap('(\\[\\]) \\1')],
  ['a()b', wrap('a[()]{2}(?=b)b')],
  ['a', wrap('(?i)a')],
  ['b', '^' + nested + '$'],
  ['bb', '^' + nested + '$'],
  ['X', '^' + captures + '$'],
  ['x', '^' + captures.slice(0, -1) + '$'],
  ['x', '^' + captures + '(?i)$'],
  ['x', '^' + '(?:x'.repeat(512) + ')'.repeat(512) + '$'],
  ['x'.repeat(512), '^' + '(?:x'.repeat(512) + ')'.repeat(512) + '$'],
];
const cases = expressions.map(([left, right]) => ['matches', left, right]);
for (const left of [
  '\u0085',
  '\ufeff',
  '\u2028',
  '\u00a0',
  '\u2029',
  '\t',
  '',
  'OFF',
  'False',
  'No',
  '0',
  'null',
  'Undefined',
  '1',
]) {
  for (const op of ['empty', 'notEmpty', 'true', 'equals', 'notEquals']) cases.push([op, left, '']);
  cases.push(['equals', left + 'A' + left, 'a']);
}
for (const left of [
  '0x10',
  '0X20',
  '0b1100',
  '0B1',
  '0o20',
  '0O77',
  '0x',
  '+0x10',
  '-0b10',
  '0O80',
  '1.01E+1',
  '+1.',
  '1e999',
  '.50',
  '-0',
  '1,2,34',
  ',',
  ' , , ',
  '  ',
  '\ufeff6\ufeff',
  '\u00856\u0085',
  '0x1000000000000081',
  '0x1000000000000080',
  '0x1000000000000180',
  '0x' + '0'.repeat(2000) + 'f',
  '0x' + 'F'.repeat(300),
  '0.0000001',
  '-Infinity',
  'NaN',
  '+infinity',
]) {
  for (const right of ['5', '0x10', '0x1000000000000100', '0x1000000000000000']) {
    for (const op of ['less', 'greater']) cases.push([op, left, right]);
  }
}
const conditions = cases.flatMap(([op, left, right]) =>
  [true, false].map((ignore) => [op, left, right, ignore, conditionHolds(op, left, right, ignore)]),
);
const keys = [
  '-1',
  '-0',
  '-2.0',
  '1.0',
  '.25',
  '1e0',
  ' \t',
  '0b10',
  '0o01',
  '0x2',
  '0x',
  '0',
  '',
  'Infinity',
  '1,0',
  '\u00850',
  '\ufeff2',
];
const values = [1e21, 0.000001, 1e-7, -0, -1e22, 1.25, [1, 1e21, 1e-7, 1.2]];
const templates = [
  '{{\ufeffitem\ufeff}}',
  '{{\u0085item\u0085}}',
  '{{ \t item \n}}',
  '{{item}} {{ item }}',
];
const loops = ['\ufeff- first  \n \u2028• second\n\ufeff\t', '\u0085one\u0085\n2) two'];
process.stdout.write(
  JSON.stringify({
    conditions,
    paths: keys.map((k) => [k, valueAt(['a', 'b', 'c'], [k]) ?? null]),
    texts: values.map((v) => [v, valueText(v)]),
    templates: templates.map((t) => [
      t,
      templatePaths(t),
      renderTemplate(t, (k) => (k === 'item' ? 'ok' : 'other')),
    ]),
    loops: loops.map((s) => [s, loopItems(s)]),
  }),
);
