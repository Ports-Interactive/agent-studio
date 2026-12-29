import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

// What an agent reads before it works here: CLAUDE.md in every chat, and the rules of an area (.claude/rules) as it touches a
// file their `paths` name. A pattern that names no file loads nothing, without a word: most rules of the native window never
// reached it for that. And one that names too much buries what matters, as 18,000 tokens did for a row of the sidebar.
const LIMIT = 6_000;
/** A page every chat of the project begins with, in tokens. */
const ALWAYS = 1_500;
/** As both CLIs' own warnings count them. */
const tokens = (text: string) => Math.ceil(text.length / 4);

const left = [
  'node_modules',
  'target',
  'build',
  'dist',
  'artifacts',
  'test-results',
  '.git',
  '.svelte-kit',
];
const files = (function walk(folder: string): string[] {
  return readdirSync(folder || '.', { withFileTypes: true }).flatMap((entry) => {
    const name = folder ? `${folder}/${entry.name}` : entry.name;
    if (entry.isDirectory()) return left.includes(entry.name) ? [] : walk(name);
    return [name];
  });
})('');

/** `a/{b,c}.ts` as `a/b.ts` and `a/c.ts`: each has to name a file of its own. */
function plain(pattern: string): string[] {
  const found = /^([^{]*)\{([^{}]*)\}(.*)$/s.exec(pattern);
  return found ? found[2].split(',').flatMap((one) => plain(found[1] + one + found[3])) : [pattern];
}

function matcher(pattern: string): RegExp {
  const signs: Record<string, string> = {
    '**/': '(?:[^/]+/)*',
    '**': '.*',
    '*': '[^/]*',
    '?': '[^/]',
  };
  const text = pattern.replace(
    /\*\*\/|\*\*|[*?]|[.+^$()|[\]\\]/g,
    (sign) => signs[sign] ?? `\\${sign}`,
  );
  return new RegExp(`^${text}$`);
}

const folder = '.claude/rules';
const rules = readdirSync(folder)
  .filter((name) => name.endsWith('.md'))
  .map((name) => {
    const text = readFileSync(join(folder, name), 'utf8').replaceAll('\r\n', '\n');
    const [, head = '', body = ''] = /^---\n(.*?)\n---\n(.*)$/s.exec(text) ?? [];
    const patterns = [...head.matchAll(/^ {2}- "(.+)"$/gm)].flatMap(([, pattern]) =>
      plain(pattern),
    );
    return { name, patterns, matchers: patterns.map(matcher), tokens: tokens(body.trim()) };
  });
const loaded = (file: string) =>
  rules.filter(({ matchers }) => matchers.some((one) => one.test(file)));

describe('what an agent reads before it works here', () => {
  it('ties each rule to files that are there', () => {
    expect(rules.filter(({ patterns }) => !patterns.length).map(({ name }) => name)).toEqual([]);
    // Both branches carry the same rules, and 1.x's lacks some of 2.0's files: there a rule has to name one at least.
    const lost = rules.flatMap(({ name, patterns, matchers }) => {
      const dead = patterns.filter((_, index) => !files.some((file) => matchers[index].test(file)));
      return existsSync('native/src') || dead.length === patterns.length
        ? dead.map((one) => `${name}: ${one}`)
        : [];
    });
    expect(lost, 'patterns that name no file').toEqual([]);
  });

  it(`brings no file more than ${LIMIT} tokens of rules`, () => {
    const all = files
      .filter((file) => /^(src|native|src-tauri|relay|scripts|tests)\//.test(file))
      .map((file) => {
        const own = loaded(file);
        return { file, own, sum: own.reduce((sum, rule) => sum + rule.tokens, 0) };
      })
      .sort((a, b) => b.sum - a.sum);
    const told = ({ file, own, sum }: (typeof all)[number]) =>
      `${sum} ${file}: ${own.map((rule) => `${rule.name.slice(0, -3)} ${rule.tokens}`).join(', ')}`;
    // One of each set of rules: a folder's files mostly have the same.
    const worst = new Map(
      all.toReversed().map((one) => [one.own.map(({ name }) => name).join(), one]),
    );
    const most = [...worst.values()].sort((a, b) => b.sum - a.sum).slice(0, 5);
    // Vitest keeps what the console says of a test that passed to itself, where an agent runs it.
    process.stdout.write(
      `The most rules a file brings, in tokens:\n${most.map((one) => `  ${told(one)}`).join('\n')}\n`,
    );
    expect(all.filter(({ sum }) => sum > LIMIT).map(told)).toEqual([]);
  });

  it(`keeps CLAUDE.md under ${ALWAYS} tokens`, () => {
    expect(tokens(readFileSync('CLAUDE.md', 'utf8').replaceAll('\r\n', '\n'))).toBeLessThanOrEqual(
      ALWAYS,
    );
  });
});
