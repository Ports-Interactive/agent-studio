import { describe, expect, it } from 'vitest';
import { z } from 'zod';
import { toolActivitySchema, type ToolActivity } from './activity';
import type { Conversation, Message } from './domain';
import { ranAgents, relatedDetail, relatedGoesOn, relatedTo } from './related';
import { summarySchema, type WorkflowSummary } from './workflow-model';

const clock = (minute: number) => `2026-12-24T12:${String(minute).padStart(2, '0')}:00.000Z`;
const at = (minute: number) => Date.parse(clock(minute));
const reply = (
  minute: number,
  status: Message['status'],
  more: Partial<Message> = {},
): Message => ({
  id: `reply-${minute}`,
  role: 'assistant',
  blocks: [],
  status,
  createdAt: clock(minute),
  runId: `run-${minute}`,
  ...(status === 'running' ? {} : { durationMs: 60_000 }),
  ...more,
});
const chat = (id: string, messages: Message[], more: Partial<Conversation> = {}): Conversation => ({
  id,
  title: `Chat ${id}`,
  settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
  createdAt: clock(0),
  updatedAt: clock(0),
  messages,
  ...more,
});
const by = (chatId: string, more = {}) => ({ startedBy: { chatId, ...more } });
const run = (id: string, more: Partial<WorkflowSummary>): WorkflowSummary =>
  summarySchema.extend({ id: z.string() }).parse({
    id,
    kind: 'run',
    revision: 1,
    updatedAt: clock(1),
    createdAt: clock(1),
    title: `Run ${id}`,
    status: 'completed',
    endedAt: clock(9),
    ...more,
  });
const agents = (
  list: Partial<ToolActivity['agents'][number]>[],
  provider = 'claude',
): Pick<Message, 'blocks'> => ({
  blocks: [
    {
      type: 'activity',
      text: 'Agents',
      tool: toolActivitySchema.parse({
        id: `${provider}:agents`,
        revision: 1,
        category: 'agent',
        name: 'Agents',
        status: 'complete',
        agents: list.map((agent, index) => ({
          id: `agent-${index}`,
          name: `Agent ${index}`,
          status: 'complete',
          ...agent,
        })),
      }),
    },
  ],
});
const shown = (asked: Parameters<typeof relatedTo>[0]) =>
  relatedTo(asked).map((one) => `${one.within ? '  ' : ''}${one.key} ${one.state}`);

describe('what a chat’s agent started', () => {
  it('lists its chats and theirs, those at work first and then the last that ended', () => {
    const chats = [
      chat('mine', []),
      chat('early', [reply(2, 'complete')], by('mine')),
      chat('late', [reply(8, 'error')], { ...by('mine'), archived: true }),
      chat('works', [reply(1, 'running')], by('mine')),
      chat('theirs', [reply(5, 'cancelled')], by('early')),
      // It stands among the user's chats, as does what its agent started.
      chat('apart', [reply(3, 'complete')], by('mine', { apart: true })),
      chat('of-apart', [], by('apart')),
      chat('other', [], by('elsewhere')),
    ];
    expect(shown({ chat: chats[0], chats, runs: [] })).toEqual([
      'chat:works running',
      'chat:late error',
      'chat:theirs cancelled',
      'chat:apart complete',
      'chat:early complete',
    ]);
    expect(shown({ chat: chats[7], chats, runs: [] })).toEqual([]);
    // Copies that name each other never loop.
    const looped = [chat('a', [], by('b')), chat('b', [], by('a'))];
    expect(shown({ chat: looped[0], chats: looped, runs: [] })).toEqual(['chat:b idle']);
  });

  it('lists the workflows it started, each with its chats and those it started in turn', () => {
    const chats = [
      chat('mine', []),
      chat('review', [reply(2, 'complete')], by('mine')),
      chat('sword', [reply(3, 'complete')]),
      chat('shield', [reply(4, 'running')]),
      chat('inner', [reply(5, 'complete')]),
    ];
    const runs = [
      run('art', { caller: 'mine', conversations: ['sword', 'gone'], endedAt: clock(20) }),
      // One a step keeps for every run about its subject is listed once.
      run('again', { caller: 'mine', conversations: ['shield', 'sword'], status: 'running' }),
      run('child', { parent: 'art', conversations: ['inner'], mode: 'dynamic' }),
      run('reviewed', { caller: 'review', status: 'failed', endedAt: clock(10) }),
      run('yours', { conversations: [] }),
      run('asks', { caller: 'elsewhere', questions: 1 }),
    ];
    const asked = { chat: chats[0], chats, runs };
    expect(shown(asked)).toEqual([
      'chat:review complete',
      'run:again running',
      '  chat:shield running',
      '  chat:sword complete',
      'run:art complete',
      'run:child complete',
      '  chat:inner complete',
      'run:reviewed error',
    ]);
    expect(shown({ ...asked, chat: chat('elsewhere', []) })).toEqual(['run:asks asking']);
    // A store older than 2026-12-20 leaves the caller out of its summaries.
    const caller = (one: WorkflowSummary) => (one.id === 'yours' ? 'old' : undefined);
    expect(shown({ chat: chat('old', []), chats, runs, caller })).toEqual(['run:yours complete']);
  });

  it('lists the sub-agents of all its replies', () => {
    const first = reply(1, 'complete', {
      ...agents([{ startMs: 60_000, elapsedMs: 120_000, model: 'claude-haiku-4-5' }]),
      settings: {
        provider: 'claude',
        model: '',
        reasoning: '',
        instructions: '',
        connectionId: 'account',
      },
    });
    const later = reply(
      10,
      'running',
      agents([{ status: 'running' }, { status: 'blocked' }, { status: 'cancelled' }], 'codex'),
    );
    const mine = chat('mine', [first, later]);
    const asked = { chat: mine, chats: [mine], runs: [] };
    expect(shown(asked)).toEqual([
      'agent:reply-10:agent-0 running',
      'agent:reply-10:agent-1 error',
      'agent:reply-10:agent-2 cancelled',
      'agent:reply-1:agent-0 complete',
    ]);
    const [, , , done] = relatedTo(asked);
    expect(done).toMatchObject({
      at: at(4),
      model: 'Haiku 4.5',
      connection: 'account',
      provider: 'claude',
    });
    expect([ranAgents(first), ranAgents(reply(2, 'complete'))]).toEqual([true, false]);
    // One left running by a reply that ended is told as nobody knows.
    const left = chat('left', [reply(1, 'error', agents([{ status: 'running' }]))]);
    expect(shown({ chat: left, chats: [left], runs: [] })).toEqual([
      'agent:reply-1:agent-0 unknown',
    ]);
  });

  it('says how each stands, and since when or when it ended', () => {
    const now = at(30);
    expect(relatedDetail({ state: 'running', at: at(28) }, now)).toBe('Running · 2m 0s');
    expect(relatedDetail({ state: 'complete', at: at(5) }, now)).toMatch(/^Finished · \d\d:05$/);
    const before = Date.parse('2026-12-20T12:05:00.000Z');
    expect(relatedDetail({ state: 'error', at: before }, now)).toMatch(/^Failed · .+, \d\d:05$/);
    expect(relatedDetail({ state: 'limited' }, now)).toBe('Usage limit');
    expect(relatedDetail({ state: 'idle' }, now)).toBe('');
    const chats = [chat('mine', []), chat('works', [reply(1, 'running')], by('mine'))];
    expect(relatedGoesOn(relatedTo({ chat: chats[0], chats, runs: [] }))).toBe(true);
    expect(relatedGoesOn([])).toBe(false);
  });
});
