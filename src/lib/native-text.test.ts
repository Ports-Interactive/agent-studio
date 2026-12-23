// What the native window's text (native/src/text, docs/MIGRATION-2.0.md, ticket 7) is compared with:
// what marked makes of the Markdown models write, odd as it may be, and the grammars highlight.js
// colors code by, which it reads from here, with what they make of some code. Recorded in the port's
// folder, where another marked or highlight.js shows as a difference:
//   UPDATE_NATIVE_TEXT=1 npx vitest run src/lib/native-text.test.ts
//
// Opt-in: the same for texts put together at random.
//   NATIVE_TEXT_CASES_OUT=<file.jsonl> npx vitest run src/lib/native-text.test.ts
//   NATIVE_TEXT_CASES=<file.jsonl> cargo test --manifest-path native/Cargo.toml text::marked -- --ignored
import { readFileSync, writeFileSync } from 'node:fs';
import hljs from 'highlight.js/lib/common';
import powershell from 'highlight.js/lib/languages/powershell';
import { Marked } from 'marked';
import { expect, test } from 'vitest';
import { codeSamples } from './native-text-code';
import { markdownSamples } from './native-text-samples';

const folder = new URL('../../native/src/text/', import.meta.url);

/** Compares a recorded file with what 1.x says now, or writes it again. */
function recorded(name: string, value: unknown) {
  const text = `${JSON.stringify(value, null, 1)}\n`;
  const file = new URL(name, folder);
  if (process.env.UPDATE_NATIVE_TEXT) writeFileSync(file, text);
  expect(readFileSync(file, 'utf8').replaceAll('\r\n', '\n')).toBe(text);
}

// As markdown.ts has it, without the marks of sites and the controls of code, which are its own.
const markdown = new Marked({ gfm: true, breaks: true });
const read = (text: string) => ({ text, html: markdown.parse(text, { async: false }) });

test('the native window reads Markdown as 1.x does', () => {
  recorded('marked/cases.json', markdownSamples.map(read));
});

// The languages markdown.ts knows.
hljs.registerLanguage('powershell', powershell);
const colored = (language: string, code: string) => ({
  language,
  code,
  html: hljs.highlight(code, { language, ignoreIllegals: true }).value,
});

/** A mode of a grammar as highlight.js has it once compiled, where what is not its own to tell is. */
type Mode = {
  scope?: string;
  beginScope?: Scopes;
  endScope?: Scopes;
  begin?: string | RegExp;
  beginRe?: RegExp;
  endRe?: RegExp;
  illegalRe?: RegExp;
  terminatorEnd?: string;
  keywordPatternRe: RegExp;
  keywords?: Record<string, [string, number]>;
  contains: Mode[];
  starts?: Mode;
  subLanguage?: string;
  __beforeBegin?: unknown;
  'on:begin'?: unknown;
  'on:end'?: unknown;
} & Partial<Record<(typeof flags)[number], boolean>>;
type Scopes = { _wrap?: string; _emit?: Record<number, boolean>; [group: number]: string };
const flags = [
  ...(['skip', 'excludeBegin', 'excludeEnd', 'returnBegin', 'returnEnd'] as const),
  ...(['endsWithParent', 'endsParent'] as const),
];

/** What the port does for each function of a grammar, by what highlight.js wrote there. */
function callback(of: unknown): string | undefined {
  if (!of) return;
  const source = String(of).replace(/\s+/g, ' ');
  const known = {
    'm.index !== 0': 'at the start',
    'resp.data._beginMatch = m[1] || m[2]': 'keep either',
    'resp.data._beginMatch = m[1]': 'keep',
    'resp.data._beginMatch !== m[1]': 'as kept',
    skipIfHasPrecedingDot: 'after no dot',
    hasClosingTag: 'a tag',
  };
  const found = Object.entries(known).find(([mark]) => source.includes(mark));
  if (!found) throw new Error(`the native window has no ${source}`);
  return found[1];
}

/** A grammar as the port reads it: its modes by number, and the expressions they share. */
function grammar(name: string) {
  hljs.highlight('', { language: name });
  const language = hljs.getLanguage(name) as unknown as Mode & {
    aliases?: string[];
    case_insensitive?: boolean;
    unicodeRegex?: boolean;
    classNameAliases: Record<string, string>;
  };
  const modes: Mode[] = [];
  const expressions: string[] = [];
  const numbered = <T>(list: T[], item: T | undefined) => {
    if (item === undefined) return;
    if (!list.includes(item)) list.push(item);
    return list.indexOf(item);
  };
  const expression = (of: string | RegExp | undefined) =>
    numbered(expressions, of === undefined ? of : typeof of === 'string' ? of : of.source);
  const scopes = (of: Scopes | undefined) =>
    of?._wrap ??
    (of && Object.keys(of._emit ?? {}).map((group) => [Number(group), of[Number(group)] || null]));
  numbered(modes, language as Mode);
  const written = [];
  for (const mode of modes)
    written.push({
      scope: mode.scope || undefined,
      beginScope: scopes(mode.beginScope),
      endScope: scopes(mode.endScope),
      begin: expression(mode === language ? undefined : mode.begin),
      end: expression(mode.endRe),
      terminator: expression(mode.terminatorEnd || undefined),
      illegal: expression(mode.illegalRe),
      words: mode.keywords && expression(mode.keywordPatternRe),
      keywords: mode.keywords && kept(mode.keywords),
      contains: mode.contains.length
        ? mode.contains.map((inner) => numbered(modes, inner))
        : undefined,
      starts: numbered(modes, mode.starts ?? undefined),
      language: mode.subLanguage,
      onBegin: callback(mode.__beforeBegin) ?? callback(mode['on:begin']),
      onEnd: callback(mode['on:end']),
      flags: flags.filter((flag) => mode[flag]).length
        ? flags.filter((flag) => mode[flag])
        : undefined,
    });
  return {
    aliases: language.aliases ?? [],
    ignoresCase: !!language.case_insensitive,
    unicode: !!language.unicodeRegex,
    scopes: language.classNameAliases,
    expressions,
    modes: written,
  };
}

/** The words of each scope, without those no text matches: some were written with a space. */
function kept(keywords: Record<string, [string, number]>) {
  const scopes: Record<string, string> = {};
  for (const [word, [scope]] of Object.entries(keywords))
    if (!/\s/.test(word)) scopes[scope] = scope in scopes ? `${scopes[scope]} ${word}` : word;
  return scopes;
}

test('the native window has the grammars 1.x colors code by', () => {
  const grammars = hljs.listLanguages().map((name) => [name, grammar(name)]);
  recorded('highlight/grammars.json', Object.fromEntries(grammars));
});

test('the native window colors code as 1.x does', () => {
  const cases = codeSamples.map(([language, code]) => colored(language, code));
  recorded('highlight/cases.json', cases);
});

/** A seeded generator, so a run can be made again. */
function random(seed: number) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n: number) => Math.floor(next() * n);
  return { below, pick: <T>(items: readonly T[]): T => items[below(items.length)] };
}

const pieces = [
  ...['a', 'b c', 'word', 'two words', 'é', '中文', '😀', '€', '1', '0', 'x', 'A', 'http', 'www'],
  ...['\n', '\n', '\n', '\n\n', '\n\n', '\n\n\n', ' ', ' ', '  ', '   ', '    ', '\t', '     '],
  ...['*', '**', '***', '_', '__', '___', '~', '~~', '~~~', '`', '``', '```', '````'],
  ...['- ', '* ', '+ ', '-', '1. ', '2) ', '10. ', '1.', '- [ ] ', '- [x] ', '[ ] ', '[X]'],
  ...[
    '> ',
    '>',
    '>> ',
    '# ',
    '## ',
    '#',
    '###### ',
    '####### ',
    '---',
    '===',
    '***',
    '- - -',
    '=',
    '--',
  ],
  ...['|', '| a | b |', '|---|---|', '|:-:|--:|', '| - |', ':-', 'a | b', '\\|', '-|-'],
  ...['[', ']', '(', ')', '![', '](', '[a](b)', '[a]: b', '[a]', '[a][a]', '[]', '[b]: <c d> "t"'],
  ...[
    '<',
    '>',
    '<b>',
    '</b>',
    '<br>',
    '<div>',
    '</div>',
    '<!-- c -->',
    '<!--',
    '-->',
    '<pre>',
    '</pre>',
  ],
  ...['<a href="x">', '</a>', '<p', '<?php', '?>', '<script>', '</script>', '<code>', '<x-y z=1>'],
  ...[
    'https://a.bc/d_e?f=g&h',
    'www.a.bc.',
    'x@y.zz',
    'mailto:a@b.co',
    '<https://a.b>',
    '<a@b.co>',
    '://',
  ],
  ...[
    '&amp;',
    '&',
    '&copy;',
    '&#35;',
    '&lt',
    '\\',
    '\\*',
    '\\[',
    '\\\\',
    '\\\n',
    '!',
    '"',
    "'",
    '"t"',
  ],
  ...[
    '.',
    ',',
    ':',
    ';',
    '?',
    '(b)',
    '(a (b) c)',
    '=',
    '+',
    '$',
    '%',
    '^',
    '\u00a0',
    '「',
    '”',
    '—',
  ],
  ...[
    '```js\nx\n```',
    '~~~\ny\n~~~',
    '    code',
    '`c`',
    '``c ` d``',
    '**b**',
    '*i*',
    '***bi***',
    '~~s~~',
  ],
];

test.runIf(process.env.NATIVE_TEXT_CASES_OUT)('texts put together at random', () => {
  const r = random(Number(process.env.NATIVE_TEXT_SEED ?? 1));
  const lines = Array.from({ length: Number(process.env.NATIVE_TEXT_COUNT ?? 40_000) }, () => {
    const text = Array.from({ length: 1 + r.below(r.pick([4, 8, 16, 40])) }, () => r.pick(pieces));
    return JSON.stringify(read(text.join('')));
  });
  writeFileSync(process.env.NATIVE_TEXT_CASES_OUT!, `${lines.join('\n')}\n`);
});
