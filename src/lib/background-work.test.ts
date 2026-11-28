import { describe, expect, it } from 'vitest';
import type { ToolActivity } from './activity';
import type { Message } from './domain';
import {
  backgroundWorkEventSchema,
  messageBackgroundWork,
  replyBackgroundWork,
  runningBackgroundWork,
} from './background-work';

const tool = (id: string, extra: Partial<ToolActivity> = {}): ToolActivity => ({
  id,
  name: 'Run command',
  revision: 1,
  category: 'tool',
  status: 'running',
  sources: [],
  agents: [],
  ...extra,
});

describe('background work', () => {
  it('lists running background commands and monitors in order with reported labels only', () => {
    const runs = runningBackgroundWork([
      tool('foreground', { commandRun: true, detail: 'Run the tests' }),
      tool('build', {
        commandRun: true,
        background: true,
        detail: 'Build the image',
        elapsedMs: 793_000,
      }),
      tool('agents', {
        category: 'agent',
        name: 'Sub-agents',
        agents: [
          { id: 'reader', name: 'Reader', status: 'running', background: true },
          { id: 'writer', name: 'Writer', status: 'running' },
          { id: 'done', name: 'Done', status: 'complete', background: true },
        ],
      }),
      tool('watch', { name: 'Monitor', operation: 'monitor', background: true }),
      tool('unnamed', { commandRun: true, background: true }),
      tool('finished', { commandRun: true, background: true, status: 'complete' }),
      tool('failed', { commandRun: true, background: true, status: 'error' }),
    ]);
    // Background sub-agents are listed with the reply's other sub-agents instead.
    expect(runs).toEqual([
      { id: 'build', kind: 'command', label: 'Build the image', elapsedMs: 793_000 },
      { id: 'watch', kind: 'monitor', label: 'Monitor' },
      { id: 'unnamed', kind: 'command', label: 'Background command' },
    ]);
    expect(runningBackgroundWork([tool('plain')])).toEqual([]);
  });

  it('shows each reply the work it started, then what the host still runs for it', () => {
    const reply = {
      role: 'assistant',
      runId: 'run-2',
      status: 'running',
      blocks: [
        {
          type: 'activity',
          text: 'Run command',
          tool: tool('build', { background: true, detail: 'Build', elapsedMs: 4000 }),
        },
      ],
    } as unknown as Message;
    const own = replyBackgroundWork(reply);
    expect(own).toEqual([{ id: 'build', kind: 'command', label: 'Build', elapsedMs: 4000 }]);
    expect(replyBackgroundWork({ ...reply, status: 'complete' })).toEqual([]);
    expect(replyBackgroundWork(undefined)).toEqual([]);
    const host = {
      at: 1000,
      runs: [
        { id: 'build', runId: 'run-2', kind: 'command' as const, label: 'Build', elapsedMs: 3000 },
        { id: 'watch', runId: 'run-2', kind: 'monitor' as const, label: 'Watch', elapsedMs: 50 },
        { id: 'server', runId: 'run-1', kind: 'command' as const, label: 'Server', elapsedMs: 9 },
      ],
    };
    // The running reply reports its own call; the host adds its other work, never another reply's.
    expect(messageBackgroundWork(reply, host)).toEqual([
      own[0],
      { id: 'watch', kind: 'monitor', label: 'Watch', elapsedMs: 50, since: 1000 },
    ]);
    const earlier = { ...reply, runId: 'run-1', status: 'complete' } as Message;
    expect(messageBackgroundWork(earlier, host)).toEqual([
      { id: 'server', kind: 'command', label: 'Server', elapsedMs: 9, since: 1000 },
    ]);
    // Replies without work share one empty list, and user messages never have any.
    const idle = { ...earlier, runId: 'run-0' } as Message;
    expect(messageBackgroundWork(idle, host)).toBe(messageBackgroundWork(idle, undefined));
    expect(messageBackgroundWork({ ...earlier, role: 'user' } as Message, host)).toEqual([]);
  });

  it('lists the work of the replies a running reply took over after its own, and only there', () => {
    const call = (id: string, extra: Partial<ToolActivity> = {}) => ({
      type: 'activity',
      text: 'Run command',
      tool: tool(id, { commandRun: true, background: true, ...extra }),
    });
    const reply = (runId: string, status: string, createdAt: string, blocks: unknown[]) =>
      ({ role: 'assistant', runId, status, createdAt, blocks }) as unknown as Message;
    // The first reply waited for its suite and was taken over by the second, which went on
    // waiting with its preview server and was taken over in turn by the running third.
    const first = reply('run-1', 'complete', '2026-11-28T12:00:00.000Z', [
      call('suite', { detail: 'Run the suite', startMs: 60_000, elapsedMs: 5000 }),
      call('built', { detail: 'Build', status: 'complete' }),
      call('watch', { name: 'Monitor', operation: 'monitor', detail: 'Watch the log' }),
    ]);
    const second = reply('run-2', 'complete', '2026-11-28T12:05:00.000Z', [
      call('server', { detail: 'Serve the preview', startMs: 1000 }),
    ]);
    const third = reply('run-3', 'running', '2026-11-28T12:08:00.000Z', [
      call('lint', { detail: 'Lint', elapsedMs: 4000 }),
    ]);
    const now = Date.parse('2026-11-28T12:10:00.000Z');
    const lint = { id: 'lint', kind: 'command', label: 'Lint', elapsedMs: 4000 };
    // Without the host's list, as on another device, each counts from when its call began.
    expect(messageBackgroundWork(third, undefined, { earlier: [second, first] }, now)).toEqual([
      lint,
      { id: 'server', kind: 'command', label: 'Serve the preview', elapsedMs: 299_000, since: now },
      { id: 'suite', kind: 'command', label: 'Run the suite', elapsedMs: 540_000, since: now },
      { id: 'watch', kind: 'monitor', label: 'Watch the log' },
    ]);
    // The host's list keeps their time, and lists what the records do not show; another
    // reply's work stays with that reply.
    const at = now - 2000;
    const run = (id: string, runId: string, label: string, elapsedMs: number) => ({
      id,
      runId,
      kind: 'command' as const,
      label,
      elapsedMs,
    });
    const host = {
      at,
      runs: [
        run('suite', 'run-1', 'Suite', 538_000),
        run('extra', 'run-1', 'Extra', 10),
        run('older', 'run-0', 'Older', 9),
      ],
    };
    expect(messageBackgroundWork(third, host, { earlier: [first] }, now)).toEqual([
      lint,
      { id: 'suite', kind: 'command', label: 'Suite', elapsedMs: 538_000, since: at },
      { id: 'extra', kind: 'command', label: 'Extra', elapsedMs: 10, since: at },
      { id: 'watch', kind: 'monitor', label: 'Watch the log' },
    ]);
    // A reply that was taken over lists none of it meanwhile, and all of it again after.
    expect(messageBackgroundWork(first, host, { carried: true })).toEqual([]);
    expect(messageBackgroundWork(first, host).map((run) => run.id)).toEqual(['suite', 'extra']);
  });

  it('accepts well-formed host lists of any length and outcomes', () => {
    const snapshot = {
      kind: 'snapshot',
      conversationId: 'chat',
      runs: [{ id: 'claude:a', runId: 'run', kind: 'monitor', label: 'Watch', elapsedMs: 5 }],
    };
    expect(backgroundWorkEventSchema.safeParse(snapshot).success).toBe(true);
    // However much work the host lists, with labels of any length.
    const many = {
      ...snapshot,
      runs: Array.from({ length: 100 }, (_, i) => ({
        ...snapshot.runs[0],
        id: `claude:${i}`,
        label: 'x'.repeat(5000),
      })),
    };
    expect(backgroundWorkEventSchema.parse(many)).toMatchObject({ runs: many.runs });
    for (const invalid of [
      { ...snapshot, runs: [{ ...snapshot.runs[0], kind: 'agent' }] },
      { ...snapshot, runs: [{ ...snapshot.runs[0], elapsedMs: -1 }] },
      { ...snapshot, conversationId: '' },
      { ...snapshot, runs: [{ ...snapshot.runs[0], runId: '' }] },
      { kind: 'tool', conversationId: 'chat', runId: 'run', tool: { id: 'claude:a' } },
    ])
      expect(backgroundWorkEventSchema.safeParse(invalid).success).toBe(false);
    const outcome = backgroundWorkEventSchema.parse({
      kind: 'tool',
      conversationId: 'chat',
      runId: 'run',
      tool: { ...tool('claude:a', { status: 'complete', background: true }), stdout: 'PRIVATE' },
    });
    expect(JSON.stringify(outcome)).not.toContain('PRIVATE');
    // A reply that handed over its process also receives its native workflows' progress.
    const workflows = { revision: 3, runs: [], limited: false };
    expect(
      backgroundWorkEventSchema.parse({
        kind: 'workflow',
        conversationId: 'chat',
        runId: 'run',
        nativeWorkflows: workflows,
      }),
    ).toMatchObject({ kind: 'workflow', nativeWorkflows: workflows });
    expect(
      backgroundWorkEventSchema.safeParse({ kind: 'workflow', conversationId: 'chat', runId: 'run' })
        .success,
    ).toBe(false);
  });
});
