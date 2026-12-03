import { describe, expect, it } from 'vitest';
import { readDefinition } from './workflow-model';
import { generalCall, statusWait, type StoreAccess } from './workflow-tools';
import type { WorkflowHost } from './workflow-engine';

// The general workflow tools as an agent calls them (docs/WORKFLOWS.md), on a store in memory.
function setup() {
  let now = Date.parse('2026-10-19T12:00:00Z');
  const docs = new Map<string, { body: unknown; revision: number; kind: string }>();
  const store: StoreAccess = {
    summaries: () => [],
    read: async (id) => {
      const doc = docs.get(id);
      return doc && { ...structuredClone(doc), events: [] };
    },
    put: async (id, kind, expected, body) => {
      const current = docs.get(id);
      if ((current?.revision ?? null) !== expected) return { ok: false, current: null };
      const revision = (current?.revision ?? 0) + 1;
      docs.set(id, { body: structuredClone(body), revision, kind });
      return { ok: true, revision, doc: { id, revision }, seq: revision };
    },
  };
  const host = {
    now: () => now,
    self: () => ({ environmentId: crypto.randomUUID(), server: false }),
  } as unknown as WorkflowHost;
  const caller = { conversationId: crypto.randomUUID(), title: 'Builder' };
  return {
    advance: (ms: number) => (now += ms),
    call: (tool: 'workflow_save' | 'workflow_read', input: unknown) =>
      generalCall(store, host, tool, input, caller).then((text) => JSON.parse(text)),
    schedules: (id: string) =>
      (
        readDefinition(docs.get(id)!.body)!.graph.nodes.find((n) => n.key === 'daily')!.config as {
          schedules: { id: string; since?: string }[];
        }
      ).schedules,
  };
}

describe('workflow_save', () => {
  it('runs a schedule an agent adds from when it saved it, and keeps that time', async () => {
    const t = setup();
    const saved = new Date('2026-10-19T12:00:00Z').toISOString();
    // Daily at 08:00: today's slot has passed, and must not start a run at once.
    const first = await t.call('workflow_save', {
      name: 'Daily',
      nodes: [
        {
          key: 'daily',
          type: 'start',
          config: { trigger: 'schedule', schedules: [{ id: 's1', every: 'days', at: '08:00' }] },
        },
        { key: 'finish', type: 'end' },
      ],
      edges: [{ source: 'daily', target: 'finish' }],
    });
    expect(t.schedules(first.id).map((s) => s.since)).toEqual([saved]);
    // Saved again an hour later without its time, the schedule keeps it; a new one takes the new
    // time.
    t.advance(3_600_000);
    const read = await t.call('workflow_read', { id: first.id });
    const nodes = read.nodes.map((n: { key: string; config: { schedules?: unknown[] } }) =>
      n.key === 'daily'
        ? {
            ...n,
            config: {
              ...n.config,
              schedules: [
                { id: 's1', every: 'days', at: '08:00' },
                { id: 's2', every: 'hours', interval: 2 },
              ],
            },
          }
        : n,
    );
    await t.call('workflow_save', {
      id: first.id,
      revision: read.revision,
      name: 'Daily',
      nodes,
      edges: read.edges,
    });
    expect(t.schedules(first.id).map((s) => s.since)).toEqual([
      saved,
      new Date('2026-10-19T13:00:00Z').toISOString(),
    ]);
  });

  it('pauses a workflow and holds a trigger to its days and hours, never starting held slots late', async () => {
    const t = setup();
    const hours = {
      days: [1, 2, 3, 4, 5],
      from: '08:00',
      to: '20:00',
      timezone: 'America/Sao_Paulo',
    };
    const first = await t.call('workflow_save', {
      name: 'Daily',
      nodes: [
        {
          key: 'daily',
          type: 'start',
          config: {
            trigger: 'schedule',
            schedules: [{ id: 's1', every: 'days', at: '08:00' }],
            hours,
          },
        },
        { key: 'finish', type: 'end' },
      ],
      edges: [{ source: 'daily', target: 'finish' }],
    });
    let read = await t.call('workflow_read', { id: first.id });
    type Node = { key: string; config: Record<string, unknown> };
    const trigger = () => read.nodes.find((n: Node) => n.key === 'daily').config;
    const again = (patch: Record<string, unknown> = {}) =>
      t.call('workflow_save', {
        id: first.id,
        revision: read.revision,
        name: 'Daily',
        nodes: read.nodes,
        edges: read.edges,
        ...patch,
      });
    const since = () => t.schedules(first.id).map((s) => s.since);
    expect(read.automatic).toBe(true);
    expect(trigger().hours).toEqual(hours);
    // Saved again as read, it keeps them, and its schedules keep their time.
    t.advance(3_600_000);
    await again();
    read = await t.call('workflow_read', { id: first.id });
    expect(trigger().hours).toEqual(hours);
    expect(since()).toEqual(['2026-10-19T12:00:00.000Z']);
    // Paused, it stays so until told otherwise, and once it goes on again the slots it held back
    // never start late.
    t.advance(3_600_000);
    await again({ automatic: false });
    read = await t.call('workflow_read', { id: first.id });
    expect(read.automatic).toBe(false);
    expect(since()).toEqual(['2026-10-19T12:00:00.000Z']);
    t.advance(3_600_000);
    await again();
    read = await t.call('workflow_read', { id: first.id });
    expect(read.automatic).toBe(false);
    t.advance(3_600_000);
    await again({ automatic: true });
    read = await t.call('workflow_read', { id: first.id });
    expect(read.automatic).toBe(true);
    expect(since()).toEqual(['2026-10-19T16:00:00.000Z']);
    await expect(again({ automatic: 'off' })).rejects.toThrow('Invalid workflow_save input');
    // Changed hours start its schedules again too; hours without a time zone are on this
    // computer's clock.
    const local = Intl.DateTimeFormat().resolvedOptions().timeZone;
    const nodes = (value: unknown) =>
      read.nodes.map((n: Node) =>
        n.key === 'daily' ? { ...n, config: { ...n.config, hours: value } } : n,
      );
    t.advance(3_600_000);
    await again({ nodes: nodes({ days: [1, 2, 3, 4, 5, 6], from: '09:00', to: '17:00' }) });
    read = await t.call('workflow_read', { id: first.id });
    expect(trigger().hours).toEqual({
      days: [1, 2, 3, 4, 5, 6],
      from: '09:00',
      to: '17:00',
      timezone: local,
    });
    expect(since()).toEqual(['2026-10-19T17:00:00.000Z']);
    // Hours that do not read, or on a clock this computer does not know, are refused.
    for (const value of [{ from: '8:00' }, { days: [7] }, 'weekdays', [1, 2]])
      await expect(again({ nodes: nodes(value) })).rejects.toThrow(
        'The hours of daily do not read: days are 0 to 6 (0 for Sunday), from and to are HH:MM.',
      );
    await expect(again({ nodes: nodes({ timezone: 'Nowhere/City' }) })).rejects.toThrow(
      'The hours of daily name a time zone this computer does not know: Nowhere/City.',
    );
    // Taken away, it starts runs at any time.
    t.advance(3_600_000);
    await again({ nodes: nodes(null) });
    read = await t.call('workflow_read', { id: first.id });
    expect(trigger()).not.toHaveProperty('hours');
    expect(since()).toEqual(['2026-10-19T18:00:00.000Z']);
  });
});

describe('workflow_status', () => {
  it('waits for its run only when asked to, with input it accepts', () => {
    const id = crypto.randomUUID();
    expect(statusWait({ id, wait: true })).toBe(id);
    expect(statusWait({ id })).toBeUndefined();
    expect(statusWait({ id, wait: false })).toBeUndefined();
    // Input the tool refuses is answered as an error, never held.
    expect(statusWait({ id, wait: 'yes' })).toBeUndefined();
    expect(statusWait({ id, wait: true, extra: 1 })).toBeUndefined();
    expect(statusWait(undefined)).toBeUndefined();
  });
});
