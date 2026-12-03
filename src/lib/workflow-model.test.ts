import { describe, expect, it } from 'vitest';
import {
  answerText,
  automaticLabel,
  definitionSchema,
  deliveryRunId,
  derivedId,
  freshKey,
  graphIssues,
  keyFrom,
  keyedChatId,
  mayContinue,
  newDefinition,
  newNode,
  nodeConfig,
  questionRequest,
  readRun,
  restartSchedules,
  startsByItself,
  summarize,
  triggerOf,
  webhookSecret,
  type RunQuestion,
  type WorkflowGraph,
} from './workflow-model';
import { questionRequestSchema } from './questions';

const user = { kind: 'user' as const };

describe('workflow model', () => {
  it('starts a definition with one manual trigger that a run can begin from', () => {
    const definition = newDefinition('Report', user, '2026-10-16T00:00:00.000Z');
    expect(definitionSchema.parse(definition)).toEqual(definition);
    expect(definition.graph.nodes.map((n) => [n.type, n.key])).toEqual([['start', 'start']]);
    expect(graphIssues(definition.graph).filter((i) => i.blocking)).toEqual([]);
  });

  it('fills step settings with defaults and keeps settings a newer release wrote', () => {
    const node = newNode('agent', { x: 1, y: 2 }, ['agent_1']);
    expect(node.key).toBe('agent_2');
    const config = nodeConfig({ type: 'agent', config: { prompt: 'Hi', future: 1 } }, 'agent');
    expect(config).toMatchObject({
      prompt: 'Hi',
      chat: 'continue',
      connectionId: '',
    });
    // A Run workflow step runs a saved workflow unless it names a goal of its own.
    expect(nodeConfig({ type: 'workflow', config: {} }, 'workflow')).toMatchObject({
      kind: 'static',
      goal: '',
      wait: true,
    });
    // Settings that no longer fit fall back to the defaults instead of failing.
    expect(nodeConfig({ type: 'wait', config: { amount: 'soon' } }, 'wait').amount).toBe(5);
  });

  it('makes keys from types and titles', () => {
    expect(freshKey('screenAction', [])).toBe('screen_action_1');
    expect(keyFrom('Review the sword', ['review_the_sword'])).toBe('review_the_sword_2');
    expect(keyFrom('3D model', [])).toBe('s_3d_model');
    expect(keyFrom('!!!', [])).toBe('step');
  });

  it('reports what keeps a graph from running', () => {
    const start = newNode('start', { x: 0, y: 0 }, []);
    const agent = newNode('agent', { x: 0, y: 0 }, [start.key]);
    const loose = newNode('notify', { x: 0, y: 0 }, [start.key, agent.key]);
    const graph: WorkflowGraph = {
      nodes: [start, agent, loose, { ...newNode('end', { x: 0, y: 0 }, []), key: agent.key }],
      edges: [
        { id: 'e1', source: start.id, sourcePort: 'out', target: agent.id },
        { id: 'e2', source: agent.id, sourcePort: 'true', target: loose.id },
        { id: 'e3', source: agent.id, sourcePort: 'out', target: start.id },
      ],
    };
    const messages = graphIssues(graph).map((i) => `${i.blocking ? '!' : '?'} ${i.message}`);
    expect(messages).toContain(`! The key ${agent.key} is used twice.`);
    expect(messages).toContain('! Agent has no true output.');
    expect(messages).toContain('! Trigger takes no input.');
    expect(messages).toContain('! Agent: write a prompt.');
    expect(messages.some((m) => m.startsWith('? End is not connected'))).toBe(true);
  });

  it('turns run questions into the question form and their answers into text', () => {
    const question: RunQuestion = {
      id: crypto.randomUUID(),
      revision: 1,
      status: 'answered',
      source: 'orchestrator',
      createdAt: 'now',
      questions: [
        {
          id: 'style',
          header: 'Style',
          question: 'Which style?',
          options: [{ label: 'Flat', description: '' }],
          multiSelect: false,
        },
        { id: 'size', header: '', question: 'Size?', options: [], multiSelect: false },
      ],
      answers: [
        { id: 'style', values: ['Flat'] },
        { id: 'size', values: ['Large'] },
      ],
    };
    expect(questionRequestSchema.safeParse(questionRequest(question)).success).toBe(true);
    expect(answerText(question)).toBe('Style: Flat\nSize?: Large');
    expect(answerText({ ...question, skipped: true })).toBe('(Skipped.)');
    const pending = { ...question, status: 'pending' as const, answers: undefined };
    expect(questionRequestSchema.safeParse(questionRequest(pending)).success).toBe(true);
  });

  it('summarizes definitions with their schedules', () => {
    const definition = newDefinition('Daily', user);
    definition.graph.nodes[0].config = {
      trigger: 'schedule',
      schedules: [
        { id: 's1', every: 'days', at: '08:30', timezone: 'America/Sao_Paulo' },
        { id: 's2', enabled: false },
      ],
    };
    const summary = summarize({
      id: crypto.randomUUID(),
      kind: 'definition',
      revision: 3,
      updatedAt: 'now',
      body: definition,
    });
    expect(summary).toMatchObject({ title: 'Daily', steps: 1 });
    expect(summary.schedules).toEqual([
      {
        id: 's1',
        nodeId: definition.graph.nodes[0].id,
        every: 'days',
        interval: 1,
        at: '08:30',
        days: [1],
        timezone: 'America/Sao_Paulo',
      },
    ]);
  });

  it('starts runs by itself always, never, or only within its hours', () => {
    const at = (time: string) => Date.parse(`2026-12-03T${time}:00Z`);
    // Always, as a workflow that says nothing.
    expect(startsByItself({}, at('03:00'))).toBe(true);
    expect(startsByItself({ automatic: 'on' }, at('03:00'))).toBe(true);
    expect(startsByItself({ automatic: 'off' }, at('12:00'))).toBe(false);
    // From its start to before its end, 08:00 to 20:00 on UTC's clock unless it says.
    const day = { automatic: 'hours' as const };
    expect(
      [at('07:59'), at('08:00'), at('19:59'), at('20:00')].map((t) => startsByItself(day, t)),
    ).toEqual([false, true, true, false]);
    // On the clock of its time zone: 08:00 in São Paulo is 11:00 UTC.
    const brazil = { ...day, hours: { from: '08:00', to: '20:00', timezone: 'America/Sao_Paulo' } };
    expect(
      [at('10:59'), at('11:00'), at('22:59'), at('23:00')].map((t) => startsByItself(brazil, t)),
    ).toEqual([false, true, true, false]);
    // An end before its start reaches past midnight, and one equal to it holds the whole day.
    const night = { ...day, hours: { from: '22:00', to: '06:00', timezone: 'UTC' } };
    expect(
      [at('21:59'), at('23:00'), at('05:59'), at('06:00')].map((t) => startsByItself(night, t)),
    ).toEqual([false, true, true, false]);
    const whole = { ...day, hours: { from: '09:00', to: '09:00', timezone: 'UTC' } };
    expect(startsByItself(whole, at('03:00'))).toBe(true);
    // A time zone this computer does not know reads UTC's clock.
    const unknown = { ...day, hours: { from: '08:00', to: '20:00', timezone: 'Nowhere/City' } };
    expect([at('07:59'), at('08:00')].map((t) => startsByItself(unknown, t))).toEqual([
      false,
      true,
    ]);
    expect(automaticLabel({})).toBe('');
    expect(automaticLabel({ automatic: 'off' })).toBe('Automatic runs off');
    expect(automaticLabel(brazil)).toBe('Automatic runs 08:00–20:00');
  });

  it('keeps when a workflow runs by itself, and restarts its schedules when that changes', () => {
    const definition = newDefinition('Daily', user, '2026-12-01T00:00:00.000Z');
    definition.graph.nodes[0].config = {
      trigger: 'schedule',
      schedules: [{ id: 's1', every: 'days', at: '09:00', since: '2026-12-01T00:00:00.000Z' }],
    };
    const hours = { from: '08:00', to: '20:00', timezone: 'America/Sao_Paulo' };
    const saved = definitionSchema.parse({ ...definition, automatic: 'hours', hours });
    expect(saved).toMatchObject({ automatic: 'hours', hours });
    expect(() =>
      definitionSchema.parse({ ...definition, hours: { ...hours, from: '8:00' } }),
    ).toThrow();
    expect(() =>
      definitionSchema.parse({ ...definition, hours: { ...hours, to: '24:00' } }),
    ).toThrow();
    // Slots it held back never start late: every schedule starts again from the change.
    const restarted = restartSchedules(saved, '2026-12-03T12:00:00.000Z');
    expect(nodeConfig(restarted.graph.nodes[0], 'start').schedules[0].since).toBe(
      '2026-12-03T12:00:00.000Z',
    );
    expect(nodeConfig(saved.graph.nodes[0], 'start').schedules[0].since).toBe(
      '2026-12-01T00:00:00.000Z',
    );
    const summary = (body: Record<string, unknown>) =>
      summarize({
        id: crypto.randomUUID(),
        kind: 'definition',
        revision: 1,
        updatedAt: 'now',
        body,
      });
    expect(summary(saved)).toMatchObject({ automatic: 'hours', hours });
    expect(summary({ ...definition, automatic: 'off', hours })).toMatchObject({
      automatic: 'off',
    });
    expect(summary({ ...definition, automatic: 'off', hours })).not.toHaveProperty('hours');
    expect(summary({ ...definition, automatic: 'on' })).not.toHaveProperty('automatic');
  });

  it('lets a workflow have many triggers and lists what computers watch, without secrets', () => {
    const definition = newDefinition('Watcher', user);
    const taken = () => definition.graph.nodes.map((n) => n.key);
    const chat = newNode('start', { x: 0, y: 200 }, taken());
    chat.config = { ...chat.config, trigger: 'chat', chat: { events: ['completed'], title: 'Build' } };
    definition.graph.nodes.push(chat);
    const hook = newNode('start', { x: 0, y: 400 }, taken());
    hook.config = { ...hook.config, trigger: 'webhook', webhook: { secret: webhookSecret() } };
    definition.graph.nodes.push(hook);
    const confirm = newNode('confirm', { x: 300, y: 0 }, taken());
    definition.graph.nodes.push(confirm);
    definition.graph.edges.push(
      { id: 'a', source: chat.id, sourcePort: 'out', target: confirm.id },
      { id: 'b', source: confirm.id, sourcePort: 'rejected', target: definition.graph.nodes[0].id },
    );
    definition.continueOn = [crypto.randomUUID()];
    definition.assistant = { conversationId: crypto.randomUUID() };
    const issues = graphIssues(definition.graph).map((i) => i.message);
    expect(issues).not.toContain('Keep one Start step.');
    expect(issues).toContain('Confirm: write what to confirm.');
    expect(issues).toContain('Manual takes no input.');
    expect(nodeConfig(chat, 'start').chat).toMatchObject({ events: ['completed'], path: '', provider: '' });
    expect(nodeConfig(definition.graph.nodes[0], 'start').webhook).toEqual({
      secret: '',
      signing: '',
    });
    const summary = summarize({
      id: crypto.randomUUID(),
      kind: 'definition',
      revision: 1,
      updatedAt: 'now',
      body: definition,
    });
    expect(summary.triggers).toEqual([
      { nodeId: chat.id, kind: 'chat', config: { events: ['completed'], title: 'Build' } },
      { nodeId: hook.id, kind: 'webhook', config: {} },
    ]);
    expect(JSON.stringify(summary)).not.toContain(nodeConfig(hook, 'start').webhook.secret);
    expect(summary).toMatchObject({
      continueOn: definition.continueOn,
      chat: definition.assistant.conversationId,
      conversations: [definition.assistant.conversationId],
    });
    expect(triggerOf({ config: { schedules: [{ id: 's' }] } })).toBe('schedule');
    expect(triggerOf({ config: {} })).toBe('manual');
    expect(mayContinue({ elsewhere: true }, 'x')).toBe(true);
    expect(mayContinue({ elsewhere: false }, 'x')).toBe(false);
    expect(mayContinue({ elsewhere: true, continueOn: ['y'] }, 'x')).toBe(false);
    expect(mayContinue({ elsewhere: true, continueOn: ['x'] }, 'x')).toBe(true);
  });

  it('lists Watch triggers for the computers that watch, and checks commands', () => {
    const definition = newDefinition('Reviews', user);
    const taken = () => definition.graph.nodes.map((n) => n.key);
    const watch = newNode('start', { x: 0, y: 200 }, taken());
    watch.config = { trigger: 'watch', watch: { script: '' }, overlap: 'skip' };
    definition.graph.nodes.push(watch);
    const command = newNode('command', { x: 0, y: 400 }, taken());
    command.config = { ...command.config, params: { 'Bad Name': 'x', good: '{{trigger.id}}' } };
    definition.graph.nodes.push(command);
    definition.graph.edges.push({ id: 'a', source: watch.id, sourcePort: 'out', target: command.id });
    const issues = graphIssues(definition.graph).map((i) => i.message);
    expect(issues).toContain(`${watch.title}: write its command.`);
    expect(issues).toContain(`${command.title}: write its command.`);
    expect(issues).toContain(
      `${command.title}: name the value Bad Name with lowercase letters, digits and _.`,
    );
    expect(nodeConfig(watch, 'start')).toMatchObject({
      overlap: 'skip',
      watch: { shell: 'bash', every: 5, unit: 'minutes', id: 'id', version: '', initial: false },
    });
    expect(nodeConfig(command, 'command')).toMatchObject({ shell: 'bash', timeout: 0 });
    const summary = summarize({
      id: crypto.randomUUID(),
      kind: 'definition',
      revision: 1,
      updatedAt: 'now',
      body: definition,
    });
    expect(summary.triggers).toEqual([{ nodeId: watch.id, kind: 'watch', config: { script: '' } }]);
  });

  it('derives the same ids from the same parts on every computer', async () => {
    const id = await keyedChatId('w', 'n', 'https://github.com/o/r/pull/1');
    expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-8[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(await keyedChatId('w', 'n', 'https://github.com/o/r/pull/1')).toBe(id);
    expect(await keyedChatId('w', 'n', 'https://github.com/o/r/pull/2')).not.toBe(id);
    expect(await deliveryRunId('w', 'n', 'd1')).not.toBe(await derivedId('w:n:d1'));
  });

  it('reads runs with defaults for parts older writers left out', () => {
    const run = readRun({
      mode: 'dynamic',
      status: 'running',
      createdAt: 'a',
      updatedAt: 'a',
      startedAt: 'a',
      createdBy: user,
      driver: { preferred: crypto.randomUUID() },
    });
    expect(run).toMatchObject({
      title: 'Workflow',
      notes: [],
      agents: [],
      inbox: [],
      driver: { elsewhere: true },
    });
    expect(readRun({ mode: 'other' })).toBeUndefined();
  });
});
