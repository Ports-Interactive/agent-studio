import { describe, expect, it } from 'vitest';
import { applyRunEvent, retainRunEvent } from './activity.ts';
import type { Conversation, Message, RunEvent } from './domain.ts';
import { latestMemoryUse, memoryUseSchema, type MemoryUse } from './memory-use.ts';
import { emptyShared, mergeShared } from './sync.ts';

const run = '00000000-0000-4000-8000-000000000001';
const patch = {
  path: '/home/me/.claude/projects/-home-me-app/memory/tide.md',
  kind: 'modified',
  hunks: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ['-ebb', '+flood'] }],
};
const use = (revision: number, more: Partial<MemoryUse> = {}): MemoryUse =>
  memoryUseSchema.parse({
    version: 1,
    revision,
    runId: run,
    given: [
      { path: '/home/me/app/CLAUDE.md', kind: 'Project', tokens: 5600 },
      { path: '/home/me/app/.claude/rules/chart.md', by: '/home/me/app/chart.ts', at: 1200 },
    ],
    wrote: [{ id: 'claude:a', at: 900, file: patch }],
    ...more,
  });
const reply = (more: Partial<Message> = {}): Message => ({
  id: 'reply',
  role: 'assistant',
  status: 'running',
  runId: run,
  createdAt: '2026-12-27T10:00:00.000Z',
  blocks: [],
  ...more,
});

describe('what a reply knew of memories and instructions', () => {
  it('is the latest its own run reported', () => {
    const message = reply();
    applyRunEvent(message, { kind: 'memory', memory: use(2) });
    applyRunEvent(message, { kind: 'memory', memory: use(1, { given: [] }) });
    expect(message.memory).toEqual(use(2));
    const other = '00000000-0000-4000-8000-000000000002';
    applyRunEvent(message, { kind: 'memory', memory: { ...use(3), runId: other } });
    applyRunEvent(message, { kind: 'memory', memory: { ...use(4), given: undefined } as never });
    expect(message.memory).toEqual(use(2));
    applyRunEvent(message, {
      kind: 'memory',
      memory: use(5, { named: [{ name: 'review' }, { name: 'build', path: '/skills/build' }] }),
    });
    expect(message.memory?.named).toHaveLength(2);
    const user = reply({ role: 'user', status: 'complete' });
    applyRunEvent(user, { kind: 'memory', memory: use(1) });
    expect(user.memory).toBeUndefined();
  });

  it('goes to a device as one record, whichever came last', () => {
    const events: RunEvent[] = [];
    retainRunEvent(events, { kind: 'memory', memory: use(2) });
    retainRunEvent(events, { kind: 'memory', memory: use(3) });
    retainRunEvent(events, { kind: 'memory', memory: use(1) });
    retainRunEvent(events, { kind: 'memory' });
    expect(events).toEqual([{ kind: 'memory', memory: use(3) }]);
    expect(latestMemoryUse(undefined, use(1))).toEqual(use(1));
    expect(latestMemoryUse(use(1), use(1, { wrote: [] }))).toEqual(use(1));
  });

  it('stays when an app that does not know of it saves the chat', () => {
    const chat = (messages: Message[], updatedAt: string): Conversation => ({
      id: '00000000-0000-4000-8000-0000000000c1',
      title: 'Tides',
      settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
      createdAt: '2026-12-27T10:00:00.000Z',
      updatedAt,
      messages,
    });
    const done = reply({ status: 'complete', memory: use(2) });
    const { memory: _, ...without } = done;
    const shared = (one: Conversation) => ({ ...emptyShared(), conversations: [one] });
    const [with_, older] = [
      shared(chat([done], '2026-12-27T10:01:00.000Z')),
      shared(chat([without], '2026-12-27T10:05:00.000Z')),
    ];
    // Whichever of the two is this device's, whatever both had before.
    for (const base of [emptyShared(), with_, shared(chat([], '2026-12-27T10:00:00.000Z'))])
      for (const [local, remote] of [
        [with_, older],
        [older, with_],
      ]) {
        const [kept, ...copies] = mergeShared(base, local, remote).conversations;
        expect(copies).toEqual([]);
        expect(kept.messages[0].memory).toEqual(use(2));
      }
  });

  it('says what cannot be a record of it', () => {
    for (const wrong of [
      { ...use(1), given: [{ path: '' }] },
      { ...use(1), wrote: [{ id: 'a', file: { ...patch, path: 'a\nb' } }] },
      { ...use(1), runId: 'run' },
      { ...use(1), version: 0 },
    ])
      expect(memoryUseSchema.safeParse(wrong).success).toBe(false);
  });
});
