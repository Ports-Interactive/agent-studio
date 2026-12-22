import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from 'svelte/compiler';
import { expect, it } from 'vitest';
import { recalled, type ChatRecall } from './chat-recall';
import { revealedDisclosures } from './disclosures';
import { pageScrollReport } from './page-scroll';

it('keeps each part of a chat apart and forgets what is cleared', () => {
  const chat: ChatRecall = new Map();
  const footer = recalled(chat, 'reply/footer');
  const viewer = recalled(chat, 'artifact/page');
  footer.set('expanded', 'files');
  viewer.set('tab', 'source');
  viewer.set('page', [{ path: [], x: 0, y: 1200 }]);
  expect(recalled(chat, 'reply/footer').get('expanded')).toBe('files');
  expect(recalled(chat, 'artifact/page').get('expanded')).toBeUndefined();
  // Forgetting a value leaves the rest; forgetting the last drops the part.
  viewer.set('tab', undefined);
  expect(viewer.get('page')).toEqual([{ path: [], x: 0, y: 1200 }]);
  footer.set('expanded', undefined);
  expect(chat.has('reply/footer')).toBe(false);
  viewer.clear();
  expect(chat.size).toBe(0);
});

it('recalls nothing outside a chat or without a scope', () => {
  for (const part of [recalled(undefined, 'reply'), recalled(new Map(), undefined)]) {
    part.set('expanded', 'usage');
    expect(part.get('expanded')).toBeUndefined();
  }
});

/** Whether a disclosure mounts open. */
const open = (
  disclosures: ReturnType<typeof revealedDisclosures>,
  key: string,
  initial?: boolean,
) => disclosures.open(() => key, initial);

it('mounts disclosures as the reader left them in their chat', () => {
  const chat: ChatRecall = new Map();
  const first = revealedDisclosures(recalled(chat, 'reply/'));
  first.toggled('history', true);
  first.toggled('tool:a', true);
  first.toggled('tool:b', true);
  first.toggled('tool:b', false);
  // A running call's row is never recalled.
  first.toggled('tool:live', true, false);
  expect(first.has('tool:live')).toBe(true);

  const again = revealedDisclosures(recalled(chat, 'reply/'));
  expect(open(again, 'history')).toBe(true);
  expect(again.has('history')).toBe(true);
  expect(open(again, 'tool:a')).toBe(true);
  // Closed by the reader: closed, even where it would start open.
  expect(open(again, 'tool:b', true)).toBe(false);
  expect(again.has('tool:b')).toBe(false);
  expect(open(again, 'tool:live')).toBe(false);
  expect(open(again, 'group', true)).toBe(true);
  // Another part of the chat recalls its own.
  expect(open(revealedDisclosures(recalled(chat, 'other/')), 'history')).toBe(false);
  // Without a chat, disclosures start as they always did.
  const plain = revealedDisclosures();
  plain.toggled('history', true);
  expect(plain.has('history')).toBe(true);
  expect(open(plain, 'history')).toBe(false);
});

it('recalls the live activity of a running reply apart from the Work history it becomes', () => {
  const chat: ChatRecall = new Map();
  let view = 'live';
  const running = revealedDisclosures(recalled(chat, 'reply/'), () => view);
  running.toggled('group:1', true);
  const live = revealedDisclosures(recalled(chat, 'reply/'), () => 'live');
  expect(open(live, 'group:1')).toBe(true);
  // Finished, the reply's Work history starts collapsed, and keeps what is opened in it.
  view = 'history';
  expect(open(running, 'group:1')).toBe(false);
  running.toggled('group:2', true);
  const finished = revealedDisclosures(recalled(chat, 'reply/'), () => 'history');
  expect(open(finished, 'group:1')).toBe(false);
  expect(open(finished, 'group:2')).toBe(true);
  expect(finished.has('group:2')).toBe(true);
  expect(finished.has('group:1')).toBe(false);
});

it('leaves every disclosure to the reader once it is drawn', () => {
  // An `open` attribute is written again with whatever else of its element changes, over what the
  // reader did since: a file a running reply edited closed the calls they had opened (2026-12-20).
  // `bind:open` writes it apart, only as what it reads changes.
  type Node = { type?: string; name?: string; attributes?: Node[]; value?: unknown };
  const written: string[] = [];
  const visit = (node: unknown, file: string) => {
    if (!node || typeof node !== 'object') return;
    if (Array.isArray(node)) return node.forEach((each) => visit(each, file));
    const { type, name, attributes } = node as Node;
    if (type === 'RegularElement' && name === 'details')
      for (const attribute of attributes ?? [])
        if (attribute.type === 'Attribute' && attribute.name === 'open' && attribute.value !== true)
          written.push(file);
    for (const child of Object.values(node)) visit(child, file);
  };
  const files = readdirSync('src', { recursive: true, encoding: 'utf8' }).filter((file) =>
    file.endsWith('.svelte'),
  );
  expect(files.length).toBeGreaterThan(50);
  for (const file of files) {
    const source = readFileSync(join('src', file), 'utf8');
    if (source.includes('<details')) visit(parse(source, { modern: true }).fragment, file);
  }
  expect(written, 'Give these disclosures bind:open instead of open={…}.').toEqual([]);
});

it('accepts only a scroll report from the frame given its token', () => {
  const places = [
    { path: [], x: 0, y: 1200 },
    { path: [1, 0, 3], x: 40, y: 0 },
  ];
  const report = { type: 'studio-artifact-scroll', token: 'loading', places };
  expect(pageScrollReport(report, 'loading')).toEqual(places);
  expect(pageScrollReport({ ...report, places: [] }, 'loading')).toEqual([]);
  // Right-to-left pages scroll to negative offsets.
  expect(pageScrollReport({ ...report, places: [{ path: [], x: -80, y: 3 }] }, 'loading')).toEqual([
    { path: [], x: -80, y: 3 },
  ]);
  for (const bad of [
    null,
    'studio-artifact-scroll',
    { ...report, token: 'earlier' },
    { ...report, type: 'studio-visualization-size' },
    { ...report, places: 'all' },
    { ...report, places: [{ path: [-1], x: 0, y: 0 }] },
    { ...report, places: [{ path: [0.5], x: 0, y: 0 }] },
    { ...report, places: [{ path: '1/2', x: 0, y: 0 }] },
    { ...report, places: [{ path: [], x: Number.NaN, y: 0 }] },
    { ...report, places: [{ path: [], x: 0, y: Infinity }] },
    { ...report, places: [{ path: [], x: '1', y: 0 }] },
    { ...report, places: [null] },
  ])
    expect(pageScrollReport(bad, 'loading')).toBeUndefined();
  expect(pageScrollReport(report, '')).toBeUndefined();
});
