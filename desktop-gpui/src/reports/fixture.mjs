// Disposable version of tests/{cost,time}-report.spec.ts. Keep these chats out of
// a real workspace. The default clock is the one used by the 1.x browser specs.
import { randomUUID } from 'node:crypto';

function initialWorkspace() {
  return {
    version: 3,
    fleet: { computers: [], environments: [], accounts: [], connections: [] },
    preferences: { lastProvider: 'codex', modelByProvider: {}, reasoningByProvider: {} },
    conversations: [],
  };
}

export const referenceClock = Date.UTC(2026, 11, 6, 20, 10);

export function reportFixture(now = referenceClock) {
  const anchor = new Date(now);
  function at(day, hour) {
    if (now === referenceClock) return Date.UTC(2026, 10, day, hour + 5);
    const value = new Date(
      anchor.getFullYear(),
      anchor.getMonth(),
      anchor.getDate() + day - 36,
      hour,
    );
    // The last row should have finished even when the integration uses the real clock.
    if (day === 36 && value.getTime() + 3600000 > now) {
      const midnight = new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate());
      return Math.max(midnight.getTime(), now - 3600000);
    }
    return value.getTime();
  }

  function workspaceOf(fill) {
    const workspace = initialWorkspace();
    const { fleet } = workspace;
    const computerId = '22222222-2222-4222-8222-222222222222';
    const environmentId = '11111111-1111-4111-8111-111111111111';
    fleet.computers.push({ id: computerId, name: 'Desktop' });
    fleet.environments.push({
      id: environmentId,
      computerId,
      name: 'Windows',
      platform: 'windows',
    });
    const connect = (provider, name) => {
      const accountId = randomUUID();
      const connectionId = randomUUID();
      fleet.accounts.push({ id: accountId, name, provider, purpose: 'personal' });
      fleet.connections.push({ id: connectionId, environmentId, accountId, profile: 'isolated' });
      return { provider, connectionId };
    };
    const work = connect('claude', 'Work');
    const home = connect('claude', 'Home');
    const codex = connect('codex', 'Work');
    connect('claude', 'Spare');
    const reply = (
      { provider, connectionId },
      model,
      start,
      minutes,
      amount,
      { week, timed = true } = {},
    ) => {
      const runId = randomUUID();
      const durationMs = Math.min(minutes * 60_000, Math.max(1, now - start));
      const createdAt = new Date(start).toISOString();
      const settings = { provider, connectionId, model, reasoning: '', instructions: '' };
      const point = (checkedAt, usedPercent) => ({
        checkedAt: Math.floor(checkedAt / 1000),
        windows: [{ id: 'weekly', label: 'Weekly', usedPercent, resetsAt: at(37, 8) / 1000 }],
        balance: null,
        extraUsed: null,
        currency: null,
      });
      const [before, after] = week ?? [0, 0];
      const message = {
        id: randomUUID(),
        role: 'assistant',
        status: amount == null ? 'error' : 'complete',
        ...(amount == null ? { error: 'Connection lost' } : {}),
        createdAt,
        durationMs,
        runId,
        settings,
        blocks: [{ type: 'markdown', text: 'Done.' }],
        usage: {
          input: 1000,
          output: 100,
          model,
          scope: 'reply',
          ...(amount == null
            ? {}
            : provider === 'codex'
              ? { replyCredits: amount }
              : { costUsd: amount, costFrom: 0 }),
        },
        ...(week || amount == null
          ? {
              accountUsage: {
                version: 1,
                revision: 2,
                runId,
                before: point(start, before),
                after: point(start + durationMs, after),
              },
            }
          : {}),
        ...(timed
          ? {
              timeSpent: {
                version: 1,
                revision: 1,
                runId,
                spent: { thinking: durationMs },
                timeline: { kinds: ['thinking'], runs: [0, durationMs] },
              },
            }
          : {}),
      };
      const asked = {
        id: randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt,
        blocks: [{ type: 'markdown', text: 'Go on' }],
      };
      workspace.conversations.push({
        id: randomUUID(),
        title: `Chat ${workspace.conversations.length + 1}`,
        titleStatus: 'generated',
        archived: true,
        settings,
        createdAt,
        updatedAt: createdAt,
        messages: [asked, message],
      });
    };
    fill(reply, { work, home, codex });
    return workspace;
  }
  const spentWorkspace = () =>
    workspaceOf((reply, { work, home, codex }) => {
      reply(work, 'claude-opus-5-5', at(10, 10), 60, 40, { timed: false });
      reply(work, 'claude-opus-5-5', at(23, 10), 60, 80);
      reply(home, 'claude-fable-5-2', at(24, 14), 30, 20);
      reply(work, 'claude-opus-5-5', at(30, 9), 120, 60, { week: [10, 16] });
      reply(home, 'claude-fable-5-2', at(32, 14), 60, 100, { week: [20, 40] });
      reply(codex, 'gpt-6.2-astra', at(34, 22), 30, 250, { week: [5, 9] });
      reply(home, 'claude-fable-5-2', at(35, 9), 5, null, { week: [40, 40] });
      reply(work, 'claude-opus-5-5', at(36, 10), 60, 30, { week: [16, 19] });
    });
  function timedChat() {
    const call = (id, fields) => ({
      type: 'activity',
      text: 'Bash',
      tool: {
        id,
        revision: 1,
        category: 'tool',
        name: 'Bash',
        status: 'complete',
        facts: [],
        sources: [],
        agents: [],
        ...fields,
      },
    });
    const note = (id, text) => ({ type: 'activity', text, progress: { id, revision: 1 } });
    const workspace = initialWorkspace();
    const at = '2026-11-24T10:00:00.000Z';
    const runId = randomUUID();
    const message = (fields) => ({
      id: randomUUID(),
      role: 'assistant',
      status: 'complete',
      createdAt: at,
      blocks: [{ type: 'markdown', text: 'Done.' }],
      ...fields,
    });
    const tests = { command: 'npm test', commandRun: true };
    workspace.conversations.push({
      id: randomUUID(),
      title: 'Timed chat',
      archived: true,
      createdAt: at,
      updatedAt: at,
      settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
      messages: [
        message({ durationMs: 60_000 }),
        message({ role: 'user', blocks: [{ type: 'markdown', text: 'Fix the build' }] }),
        message({
          runId,
          durationMs: 600_000,
          timeSpent: {
            version: 1,
            revision: 2,
            runId,
            spent: {
              commands: 360_000,
              thinking: 150_000,
              calls: 60_000,
              waiting: 27_000,
              writing: 3000,
            },
            requests: 42,
            retries: 1,
            timeline: {
              kinds: ['waiting', 'thinking', 'calls', 'commands', 'writing'],
              runs: [0, 27_000, 1, 150_000, 2, 60_000, 3, 360_000, 4, 3000],
            },
            steps: [
              { at: 27_000, title: 'Find the cause' },
              { at: 237_000, title: 'Run the tests' },
              { at: 597_000 },
            ],
            notes: [
              { at: 30_000, id: 'n1' },
              { at: 240_000, id: 'n2' },
            ],
          },
          blocks: [
            note('n1', 'Reading the build script'),
            note('n2', 'Running the tests'),
            call('agents', {
              category: 'agent',
              name: 'Sub-agents',
              agents: [
                {
                  id: 'a1',
                  name: 'Explore the relay',
                  status: 'complete',
                  startMs: 40_000,
                  elapsedMs: 90_000,
                },
              ],
            }),
            call('s', {
              parentId: 'a1',
              command: 'rg sync src',
              commandRun: true,
              startMs: 50_000,
              elapsedMs: 20_000,
            }),
            call('a', { ...tests, startMs: 240_000, elapsedMs: 150_000 }),
            call('b', { ...tests, startMs: 400_000, elapsedMs: 140_000, status: 'error' }),
            call('c', {
              name: 'Write',
              path: 'C:\\repo\\notes.md',
              elapsedMs: 30_400,
              writeMs: 30_000,
            }),
            ...Array.from({ length: 6 }, (_, i) =>
              call(`d${i}`, {
                command: `node step-${i}.mjs`,
                commandRun: true,
                elapsedMs: 9000 - i * 1000,
              }),
            ),
            { type: 'markdown', text: 'Done.' },
          ],
        }),
      ],
    });
    return workspace.conversations[0];
  }

  const workspace = spentWorkspace();
  const timed = timedChat();
  if (now !== referenceClock) {
    const when = new Date(at(24, 5)).toISOString();
    timed.createdAt = timed.updatedAt = when;
    for (const message of timed.messages) message.createdAt = when;
  }
  workspace.conversations.push(timed);
  return { workspace, now, chatId: timed.id, replyId: timed.messages.at(-1).id };
}
