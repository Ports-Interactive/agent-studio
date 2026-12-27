import { closeSync, openSync, readFileSync, readdirSync, writeSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'vitest';
import { commandReads, type Look } from './command-reads';
import { lookKeys, pathKey, readSummary, saidText, shortPath } from './read-summary';

type Case = {
  command: string;
  shell?: string;
  folder?: string;
  /** What it looks at, as `told` writes it, or null where it does anything else. */
  looks: string[] | null;
  plain?: boolean;
  /** What its row says, where a case is about that. */
  line?: string | null;
};
// The app's own reader is held to the same ones (src-tauri/core/src/command_reads/tests.rs).
const cases = (
  JSON.parse(
    readFileSync(
      new URL('../../src-tauri/core/src/command_reads/cases.json', import.meta.url),
      'utf8',
    ),
  ) as (Case | { about: string })[]
).filter((own): own is Case => 'command' in own);

const told = ({ act, path, lines, text }: Look) =>
  `${act} ${path ?? (act === 'git' ? '-' : '?')}${lines.length || path === undefined ? ' ' : ''}${lines
    .map(([first, last]) => `${first}-${last}`)
    .join(',')}${text === undefined ? '' : ` "${text}"`}`.replace('- ', '-');

test.each(cases)('$command', ({ command, shell, folder, looks, plain, line }) => {
  const reads = commandReads(command, shell);
  expect(reads?.looks.map(told) ?? null).toEqual(looks);
  if (!reads) return;
  expect(reads.plain).toBe(plain ?? false);
  if (line === undefined) return;
  const summary = readSummary(reads, folder);
  expect(summary ? saidText(summary) : null).toBe(line);
});

/**
 * Writes down what the page tells of every command of a copy of the app's data, which REAL_CHATS
 * names, for the app's reader to be compared with (`every_command_of_a_copy_is_told_as_the_page_tells_it`).
 * Do so after a change of either: `REAL_CHATS=<copy> npx vitest run src/lib/command-reads.test.ts`.
 */
test.runIf(process.env.REAL_CHATS)('every command of a copy is told', { timeout: 0 }, () => {
  const copy = process.env.REAL_CHATS!;
  const out = openSync(join(copy, 'commands.jsonl'), 'w');
  const known = new Set<string>();
  const chats = join(copy, 'chats');
  for (const file of readdirSync(chats).filter((name) => name.endsWith('.json'))) {
    const chat = JSON.parse(readFileSync(join(chats, file), 'utf8'));
    const folder: string | undefined = chat.location?.path;
    for (const message of chat.messages ?? [])
      for (const { tool } of message.blocks ?? []) {
        if (!tool?.command || known.has(tool.command)) continue;
        known.add(tool.command);
        const { command, shell } = tool;
        const reads = commandReads(command, shell);
        const summary = reads && readSummary(reads, folder);
        const looks = reads?.looks.map(told) ?? null;
        const line = summary ? saidText(summary) : null;
        const own = { command, shell, folder, looks, plain: reads?.plain, line };
        writeSync(out, `${JSON.stringify(own)}\n`);
      }
  }
  closeSync(out);
  expect(known.size).toBeGreaterThan(0);
});

test('no command is too deep, too wide or too long to tell', () => {
  // Each would take the stack or the time of the page along if it were gone through to its end.
  expect(commandReads('('.repeat(50_000))).toBeUndefined();
  expect(commandReads('$('.repeat(50_000))).toBeUndefined();
  expect(commandReads('`'.repeat(9_999))).toBeUndefined();
  expect(commandReads('@('.repeat(50_000), 'powershell')).toBeUndefined();
  expect(commandReads(`cat ${'{a,b}'.repeat(60)}`)?.looks).toEqual([{ act: 'read', lines: [] }]);
  const loops = 'for a in 1 2 3 4 5 6 7 8 9; do '.repeat(12);
  const ends = '; done'.repeat(12);
  expect(commandReads(`${loops}cat f$a.txt${ends}`)?.looks.length).toBeLessThan(41);
  const long = `cat a.txt; ${'echo "x"; '.repeat(20_000)}`;
  expect(commandReads(long)?.looks).toEqual([{ act: 'read', path: 'a.txt', lines: [] }]);
});

test('a path shows its end, and whole where that says less', () => {
  const folder = 'E:\\work\\one';
  expect(shortPath('E:\\work\\one\\native\\src\\chat\\items.rs', folder)).toBe('…/chat/items.rs');
  expect(shortPath('e:/WORK/one/src/lib/a.ts', folder)).toBe('src/lib/a.ts');
  expect(shortPath('CLAUDE.md', folder)).toBe('CLAUDE.md');
  expect(shortPath('/home/me/work/a.ts', '/home/me/other')).toBe('…/work/a.ts');
  expect(shortPath('E:\\work\\one', folder)).toBe('one');
  // On Linux a folder can be called by one letter.
  expect(shortPath('/e/a.ts', '/home/me')).toBe('/e/a.ts');
});

test('a file counts once however its path was written', () => {
  const folder = 'E:\\work\\one';
  const reads = commandReads('cat src/a.ts /e/work/one/src/A.ts ./src/a.ts; ls src E:/work/one')!;
  expect(lookKeys(reads, 'read', folder)).toEqual(['src/a.ts']);
  expect(lookKeys(reads, 'list', folder)).toEqual(['src', '.']);
  expect(pathKey('./src/a.ts', folder)).toBe('src/a.ts');
  expect(pathKey('E:\\Work\\One\\src\\a.ts', folder)).toBe('src/a.ts');
});
