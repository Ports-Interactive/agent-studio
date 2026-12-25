import { describe, expect, it } from 'vitest';
import {
  answerText,
  definitionSchema,
  deliveryRunId,
  derivedId,
  freshKey,
  graphIssues,
  heldBack,
  hoursLabel,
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
    // A list tells its next start, which its hours may put off.
    definition.graph.nodes[0].config = {
      ...definition.graph.nodes[0].config,
      hours: { days: [1, 2], timezone: 'UTC' },
    };
    const held = summarize({
      id: crypto.randomUUID(),
      kind: 'definition',
      revision: 4,
      updatedAt: 'now',
      body: definition,
    });
    const hours = { days: [1, 2], from: '08:00', to: '20:00', timezone: 'UTC' };
    expect(held.schedules[0].hours).toEqual(hours);
  });

  it("starts runs by itself unless paused, and only within its trigger's days and hours", () => {
    // 2026-12-03 is a Thursday; 2026-12-05 a Saturday and 2026-12-07 a Monday.
    const at = (date: string, time: string) => Date.parse(`2026-12-${date}T${time}:00Z`);
    const trigger = (hours?: Record<string, unknown>) => ({
      graph: { nodes: [{ id: 't', type: 'start', config: { trigger: 'watch', hours } }] },
    });
    // At any time, as a trigger that says nothing; never while its workflow is paused.
    expect(startsByItself(trigger(), 't', at('05', '03:00'))).toBe(true);
    expect(startsByItself({ ...trigger(), automatic: true }, 't', at('05', '03:00'))).toBe(true);
    expect(heldBack({ ...trigger(), automatic: false }, 't', at('03', '12:00'))).toBe(
      'Automatic runs off',
    );
    // Monday to Friday, from its start to before its end, on UTC's clock unless it says.
    const weekdays = trigger({ days: [1, 2, 3, 4, 5] });
    expect(
      [at('03', '07:59'), at('03', '08:00'), at('03', '19:59'), at('03', '20:00')].map((t) =>
        startsByItself(weekdays, 't', t),
      ),
    ).toEqual([false, true, true, false]);
    expect(
      [at('05', '12:00'), at('06', '12:00'), at('07', '12:00')].map((t) =>
        startsByItself(weekdays, 't', t),
      ),
    ).toEqual([false, false, true]);
    expect(heldBack(weekdays, 't', at('05', '12:00'))).toBe('Outside its days and hours');
    // Every day from 08:00 to 20:00 when it names neither.
    expect(startsByItself(trigger({}), 't', at('05', '12:00'))).toBe(true);
    expect(startsByItself(trigger({}), 't', at('05', '21:00'))).toBe(false);
    // On the clock of its time zone: 08:00 in São Paulo is 11:00 UTC, and its days are its own.
    const brazil = trigger({ days: [1, 2, 3, 4, 5], timezone: 'America/Sao_Paulo' });
    expect(
      [at('03', '10:59'), at('03', '11:00'), at('03', '22:59'), at('03', '23:00')].map((t) =>
        startsByItself(brazil, 't', t),
      ),
    ).toEqual([false, true, true, false]);
    // Saturday 01:00 UTC is still Friday in São Paulo, and Monday 11:00 UTC is its Monday morning.
    expect(startsByItself(brazil, 't', at('05', '01:00'))).toBe(false);
    expect(startsByItself(brazil, 't', at('05', '11:00'))).toBe(false);
    expect(startsByItself(brazil, 't', at('07', '11:00'))).toBe(true);
    // An end before its start reaches past midnight, the hours after it belonging to the day
    // before, and one equal to its start holds its days whole.
    const friday = trigger({ days: [5], from: '22:00', to: '06:00' });
    expect(
      [at('04', '05:00'), at('04', '23:00'), at('05', '05:59'), at('05', '06:00')].map((t) =>
        startsByItself(friday, 't', t),
      ),
    ).toEqual([false, true, true, false]);
    const whole = trigger({ days: [1, 2, 3, 4, 5], from: '09:00', to: '09:00' });
    expect(startsByItself(whole, 't', at('03', '03:00'))).toBe(true);
    expect(startsByItself(whole, 't', at('05', '03:00'))).toBe(false);
    // A time zone this computer does not know reads UTC's clock.
    const unknown = trigger({ timezone: 'Nowhere/City' });
    expect(
      [at('03', '07:59'), at('03', '08:00')].map((t) => startsByItself(unknown, 't', t)),
    ).toEqual([false, true]);
    // Only its own trigger's hours hold it.
    expect(startsByItself(weekdays, 'other', at('05', '12:00'))).toBe(true);
    expect(startsByItself(weekdays, undefined, at('05', '12:00'))).toBe(true);
    // In a few words.
    const label = (days: number[], from = '08:00', to = '20:00') =>
      hoursLabel({ days, from, to, timezone: 'UTC' });
    expect(label([1, 2, 3, 4, 5])).toBe('Mon–Fri 08:00–20:00');
    expect(label([0, 1, 2, 3, 4, 5, 6], '22:00', '06:00')).toBe('Every day 22:00–06:00');
    expect(label([1, 3, 5])).toBe('Mon, Wed, Fri 08:00–20:00');
    expect(label([0, 1, 5, 6], '09:00', '09:00')).toBe('Mon, Fri–Sun');
    expect(label([])).toBe('No days 08:00–20:00');
  });

  it("keeps a pause and a trigger's hours, and restarts its schedules when they change", () => {
    const definition = newDefinition('Daily', user, '2026-12-01T00:00:00.000Z');
    const hours = {
      days: [1, 2, 3, 4, 5],
      from: '08:00',
      to: '20:00',
      timezone: 'America/Sao_Paulo',
    };
    definition.graph.nodes[0].config = {
      trigger: 'schedule',
      schedules: [{ id: 's1', every: 'days', at: '09:00', since: '2026-12-01T00:00:00.000Z' }],
      hours,
    };
    const saved = definitionSchema.parse({ ...definition, automatic: false });
    expect(saved.automatic).toBe(false);
    expect(nodeConfig(saved.graph.nodes[0], 'start').hours).toEqual(hours);
    // A trigger's hours that do not read hold it to none.
    const read = (patch: Record<string, unknown>) =>
      nodeConfig(
        { ...saved.graph.nodes[0], config: { trigger: 'watch', hours: { ...hours, ...patch } } },
        'start',
      ).hours;
    expect(read({ from: '8:00' })).toBeUndefined();
    expect(read({ to: '24:00' })).toBeUndefined();
    expect(read({ days: [7] })).toBeUndefined();
    // Neither a release's words nor a newer one's pause it.
    expect(definitionSchema.parse({ ...definition, automatic: 'off' }).automatic).toBeUndefined();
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
    expect(summary(saved)).toMatchObject({ automatic: false });
    expect(summary({ ...definition, automatic: true })).not.toHaveProperty('automatic');
    expect(summary(definition)).not.toHaveProperty('automatic');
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
