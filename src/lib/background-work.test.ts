import { describe, expect, it } from 'vitest';
import type { ToolActivity } from './activity';
import type { Message } from './domain';
import {
  backgroundWorkEventSchema,
  heardBackgroundWork,
  heardOwnTurns,
  latestReply,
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
  it('keeps a chat monitored while a Monitor runs and while its agent acts on one', () => {
    const heard = (value: object) => {
      const event = backgroundWorkEventSchema.parse({
        kind: 'snapshot',
        conversationId: 'chat',
        ...value,
      });
      return event.kind === 'snapshot' ? heardBackgroundWork(event, 5) : undefined;
    };
    const run = (kind: string) => ({ id: kind, runId: 'run', kind, label: kind, elapsedMs: 1 });
    expect(heard({ runs: [run('monitor')], monitored: true })).toEqual({
      runs: [run('monitor')],
      at: 5,
      monitored: true,
    });
    // A turn the CLI began for what a Monitor reported, with nothing left to list.
    expect(heard({ runs: [], monitored: true })).toEqual({ runs: [], at: 5, monitored: true });
    // A command left running, such as a server, keeps no chat from finishing.
    expect(heard({ runs: [run('command')], monitored: false })?.monitored).toBe(false);
    expect(heard({ runs: [run('monitor')] })?.monitored).toBe(true);
    expect(heard({ runs: [], monitored: false })).toBeUndefined();
    expect(heard({ runs: [] })).toBeUndefined();
  });

  it('tells what the turns the CLI began by itself did, apart from the work it lists', () => {
    const heard = (own?: object) => {
      const event = backgroundWorkEventSchema.parse({
        kind: 'snapshot',
        conversationId: 'chat',
        runs: [],
        monitored: false,
        ...(own ? { own } : {}),
      });
      return event.kind === 'snapshot'
        ? { work: heardBackgroundWork(event), own: heardOwnTurns(event) }
        : undefined;
    };
    const requested = '2026-12-14T13:17:53.126Z';
    // A turn's request refreshed the cache: nothing runs in the background for all that.
    expect(heard({ running: false, requested, ttl: 3600 })).toEqual({
      work: undefined,
      own: { running: false, requestedAt: Date.parse(requested), ttl: 3600 },
    });
    expect(heard({ running: true })?.own).toEqual({ running: true });
    expect(heard({ running: false, compacted: true })?.own).toEqual({
      running: false,
      compacted: true,
    });
    // An app that does not tell of them, or a time it cannot read.
    expect(heard()?.own).toBeUndefined();
    expect(heard({ running: false, requested: 'later' })?.own).toEqual({ running: false });
    expect(
      backgroundWorkEventSchema.safeParse({
        kind: 'snapshot',
        conversationId: 'chat',
        runs: [],
        own: { requested },
      }).success,
    ).toBe(false);
  });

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
    // As the chat's latest reply, the running third also lists what the host runs for others.
    expect(
      messageBackgroundWork(third, host, { earlier: [first], latest: true }, now).map(
        (run) => run.id,
      ),
    ).toEqual(['lint', 'suite', 'extra', 'older', 'watch']);
  });

  it('lists what the chat still runs with its latest reply, where the chat ends', () => {
    // A Monitor that a long reply started just before it ended ran on through two more replies,
    // whose footers showed nothing while the sidebar marked the chat as monitoring
    // (reported 2026-12-08).
    const reply = (id: string, runId: string, status = 'complete', blocks: unknown[] = []) =>
      ({
        id,
        role: 'assistant',
        runId,
        status,
        createdAt: '2026-12-08T00:00:00.000Z',
        blocks,
      }) as unknown as Message;
    const user = (id: string) => ({ id, role: 'user', text: 'Go on' }) as unknown as Message;
    const host = {
      at: 1000,
      runs: [
        {
          id: 'watch',
          runId: 'run-1',
          kind: 'monitor' as const,
          label: 'PR 5612',
          elapsedMs: 9000,
        },
        { id: 'server', runId: 'run-2', kind: 'command' as const, label: 'Serve', elapsedMs: 50 },
        {
          id: 'again',
          runId: 'run-3',
          kind: 'monitor' as const,
          label: 'PR 5612 again',
          elapsedMs: 5,
        },
      ],
    };
    const first = reply('a1', 'run-1');
    const latest = reply('a3', 'run-3');
    const messages = [user('u1'), first, user('u2'), reply('a2', 'run-2'), user('u3'), latest];
    expect(latestReply(messages)).toBe('a3');
    expect(latestReply([...messages, user('u4')])).toBe('a3');
    expect(latestReply([user('u1')])).toBeUndefined();
    // Its own work first, then the rest in the order it began.
    expect(messageBackgroundWork(latest, host, { latest: true })).toEqual([
      { id: 'again', kind: 'monitor', label: 'PR 5612 again', elapsedMs: 5, since: 1000 },
      { id: 'watch', kind: 'monitor', label: 'PR 5612', elapsedMs: 9000, since: 1000 },
      { id: 'server', kind: 'command', label: 'Serve', elapsedMs: 50, since: 1000 },
    ]);
    // The replies before it list none of it.
    expect(messageBackgroundWork(first, host, { latest: false })).toEqual([]);
    // A latest reply that runs lists its own calls first, once.
    const running = reply('a3', 'run-3', 'running', [
      {
        type: 'activity',
        text: 'Monitor',
        tool: tool('again', {
          name: 'Monitor',
          operation: 'monitor',
          background: true,
          detail: 'Own',
        }),
      },
    ]);
    expect(messageBackgroundWork(running, host, { latest: true }).map((run) => run.id)).toEqual([
      'again',
      'watch',
      'server',
    ]);
    // Without the host's list, as on another device, a reply lists only its own calls.
    expect(messageBackgroundWork(latest, undefined, { latest: true })).toEqual([]);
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
