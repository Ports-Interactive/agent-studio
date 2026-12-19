import { describe, expect, it } from 'vitest';
import {
  newNode,
  readDefinition,
  readRun,
  type NodeType,
  type WorkflowDefinition,
  type WorkflowSummary,
} from './workflow-model';
import { generalCall, statusWait, type StoreAccess } from './workflow-tools';
import { newMission, staticRun, type RunDriver, type WorkflowHost } from './workflow-engine';
import { testHost } from './workflow-test-host';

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
    command: async () => undefined,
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

/** A workflow from steps given as [key, type, config] and connections as [from, to]. */
function workflow(
  name: string,
  steps: [string, NodeType, Record<string, unknown>?][],
  links: [string, string][],
): WorkflowDefinition {
  return {
    name,
    description: '',
    graph: {
      nodes: steps.map(([key, type, config = {}]) => ({
        ...newNode(type, { x: 0, y: 0 }, []),
        id: key,
        key,
        title: key,
        config,
      })),
      edges: links.map(([source, target], i) => ({
        id: `e${i}`,
        source,
        target,
        sourcePort: 'out',
      })),
    },
    runsOn: '',
    elsewhere: true,
    createdAt: 'now',
    updatedAt: 'now',
    createdBy: { kind: 'user' },
    updatedBy: { kind: 'user' },
  };
}

/**
 * workflow_control on the engine's own store and drivers: a run this page drives takes the command
 * at its next tick, and one driven elsewhere has not taken it yet.
 */
function controlled() {
  const t = testHost();
  const drivers = new Map<string, RunDriver>();
  let summaries: WorkflowSummary[] = [];
  const store: StoreAccess = {
    summaries: () => summaries,
    read: async (id, events) => {
      const read = await t.store.read([id], events === undefined ? {} : { [id]: events });
      const doc = read.docs[0];
      return (
        doc && {
          body: doc.body,
          revision: doc.revision,
          kind: doc.kind,
          events: read.events[id] ?? [],
        }
      );
    },
    put: (id, kind, expected, body) =>
      t.store.put({ id, kind, expected, body: body as Record<string, unknown> }),
    command: async (id, kind) => {
      const driver = drivers.get(id);
      if (!driver) return undefined;
      const commandId = crypto.randomUUID();
      driver.run.commands.push({ id: commandId, kind, at: new Date(t.now()).toISOString() });
      // The page that sends a pause shows it at once.
      if (kind === 'pause' && driver.run.status === 'running') driver.run.status = 'paused';
      driver.change();
      await driver.tick();
      return driver.run.handled.includes(commandId) ? driver.run : undefined;
    },
  };
  const caller = { conversationId: crypto.randomUUID(), title: 'Builder' };
  const c = {
    t,
    caller,
    drivers,
    refresh: async () => void (summaries = (await t.store.list(0)).docs),
    control: (id: string, action: string, as = caller) =>
      generalCall(store, t.host, 'workflow_control', { id, action }, as),
    save: async (definition: WorkflowDefinition) => {
      const id = crypto.randomUUID();
      await t.store.put({
        id,
        kind: 'definition',
        expected: null,
        body: definition as unknown as Record<string, unknown>,
      });
      return id;
    },
    definition: async (id: string) => readDefinition((await t.store.read([id])).docs[0].body)!,
    /** A run of a saved workflow, driven here unless `elsewhere`. */
    async run(definition: WorkflowDefinition, definitionId: string, elsewhere = false) {
      const driver = await t.driver(
        staticRun(
          definitionId,
          definition,
          1,
          {},
          { preferred: t.environmentId, elsewhere: true },
          { kind: 'user' },
          t.now(),
        ),
      );
      if (!elsewhere) drivers.set(driver.id, driver);
      await driver.tick();
      await c.refresh();
      return driver;
    },
  };
  return c;
}
const quarters = () =>
  workflow(
    'Quarter logs',
    [
      ['start', 'start'],
      ['art', 'agent', { prompt: 'Make the quarters.' }],
      ['done', 'end', { output: 'made' }],
    ],
    [
      ['start', 'art'],
      ['art', 'done'],
    ],
  );

describe('workflow_control', () => {
  // Requested 2026-12-19, after an agent told the user only the app's buttons could stop or pause a
  // run, and asked them to.
  it('pauses, resumes and stops a run as its buttons do, its running reply too', async () => {
    const c = controlled();
    const definition = quarters();
    const driver = await c.run(definition, await c.save(definition));
    const art = c.t.started[0].id;
    const it = `run ${driver.id} "${driver.run.title}"`;
    expect(await c.control(driver.id, 'pause')).toBe(
      `Paused ${it}: nothing more of it starts until workflow_control resumes it, while replies already running end by themselves.`,
    );
    expect(driver.run).toMatchObject({ status: 'paused', detail: 'Paused' });
    expect(await c.control(driver.id, 'pause')).toBe(`R${it.slice(1)} is already paused.`);
    // A reply already running ends by itself, and nothing more starts until the run goes on.
    c.t.answer(art, 'Made all seven quarters.');
    await driver.tick();
    expect(driver.run.status).toBe('paused');
    expect(driver.run.output).toBeUndefined();
    expect(await c.control(driver.id, 'resume')).toBe(`Resumed ${it}. It is completed now.`);
    expect(driver.run.output).toBe('made');
    // Its history says it was paused and resumed, as when the user pauses it.
    const saved = await c.t.store.read([driver.id], { [driver.id]: 0 });
    const history = saved.events[driver.id].map((e) => e.text);
    expect(history.indexOf('Paused')).toBeGreaterThan(-1);
    expect(history.indexOf('Resumed')).toBeGreaterThan(history.indexOf('Paused'));
    // An ended run has nothing to stop, and cannot go on.
    expect(await c.control(driver.id, 'stop')).toBe(
      `R${it.slice(1)} has already ended (completed).`,
    );
    await expect(c.control(driver.id, 'resume')).rejects.toThrow(
      'has ended (completed) and cannot go on. workflow_run starts another.',
    );

    // A stopped run stops its running reply too.
    const second = await c.run(definition, crypto.randomUUID());
    const reply = c.t.started[1].id;
    const which = `run ${second.id} "${second.run.title}"`;
    expect(await c.control(second.id, 'resume')).toBe(`R${which.slice(1)} is running, not paused.`);
    expect(await c.control(second.id, 'stop')).toBe(
      `Stopped ${which}, with its running replies and commands.`,
    );
    expect(second.run.status).toBe('stopped');
    expect(c.t.conversations.get(reply)!.messages.at(-1)!.status).toBe('cancelled');
  });

  it('says a run driven elsewhere takes the command once its computer reads it', async () => {
    const c = controlled();
    const definition = quarters();
    const driver = await c.run(definition, await c.save(definition), true);
    const it = `Run ${driver.id} "${driver.run.title}"`;
    expect(await c.control(driver.id, 'stop')).toBe(
      `${it} stops once the computer driving it takes the change. workflow_status with wait: true answers once it has stopped.`,
    );
    expect(await c.control(driver.id, 'pause')).toBe(
      `${it} pauses once the computer driving it takes the change. workflow_status shows when it has.`,
    );
  });

  it('pauses and resumes a saved workflow’s triggers and stops every run of it still going', async () => {
    const c = controlled();
    const definition = workflow(
      'Daily',
      [
        [
          'daily',
          'start',
          {
            trigger: 'schedule',
            schedules: [{ id: 's1', every: 'days', at: '08:00', since: 'then' }],
          },
        ],
        ['art', 'agent', { prompt: 'Make the quarters.' }],
      ],
      [['daily', 'art']],
    );
    const id = await c.save(definition);
    const first = await c.run(definition, id);
    const second = await c.run(definition, id);
    const runs = `${first.id} "Daily" (running), ${second.id} "Daily" (running)`;
    // Paused, its triggers start nothing by themselves, and its runs go on unless told.
    expect(await c.control(id, 'pause')).toBe(
      `Paused "Daily": its triggers start no run by themselves until workflow_control resumes it, while Run and workflow_run still start it.\nIts runs still going: ${runs}. workflow_control pauses, resumes or stops each by its id.`,
    );
    expect((await c.definition(id)).automatic).toBe(false);
    expect(first.run.status).toBe('running');
    expect(await c.control(id, 'pause')).toMatch(
      /^"Daily" is already paused: its triggers start no run by themselves\.\nIts runs still going/,
    );
    // Going on again, its schedules start from now, so no slot held back starts late.
    c.t.advance(3_600_000);
    expect(await c.control(id, 'resume')).toMatch(
      /^Resumed "Daily": its triggers start runs by themselves again, its schedules from now\./,
    );
    const resumed = await c.definition(id);
    expect(resumed.automatic).toBeUndefined();
    expect(resumed.updatedBy).toEqual({
      kind: 'agent',
      conversationId: c.caller.conversationId,
      title: 'Builder',
    });
    expect(
      (resumed.graph.nodes[0].config as { schedules: { since: string }[] }).schedules[0].since,
    ).toBe(new Date(c.t.now()).toISOString());
    expect(await c.control(id, 'resume')).toMatch(/^"Daily" is not paused/);
    // Stopped, every run of it still going stops, and it says its triggers still start runs.
    const stopped = await c.control(id, 'stop');
    expect(stopped).toBe(
      [
        `Stopped run ${first.id} "Daily", with its running replies and commands.`,
        `Stopped run ${second.id} "Daily", with its running replies and commands.`,
        'Its triggers still start runs by themselves: pause it to keep them from starting more.',
      ].join('\n'),
    );
    expect([first.run.status, second.run.status]).toEqual(['stopped', 'stopped']);
    await c.refresh();
    expect(await c.control(id, 'stop')).toBe(
      'No run of "Daily" is going on.\nIts triggers still start runs by themselves: pause it to keep them from starting more.',
    );
    await c.control(id, 'pause');
    await c.refresh();
    expect(await c.control(id, 'stop')).toBe('No run of "Daily" is going on.');
  });

  it('leaves its own dynamic workflow to its orchestrator, and refuses ids and actions it does not know', async () => {
    const c = controlled();
    const orchestrator = { conversationId: crypto.randomUUID(), title: 'Orchestrator' };
    const id = crypto.randomUUID();
    await c.t.store.put({
      id,
      kind: 'run',
      expected: null,
      body: newMission({
        title: 'Quarters',
        text: 'Make the quarters.',
        orchestrator: { provider: 'claude', connectionId: '', model: '', reasoning: '' },
        driver: { preferred: c.t.environmentId, elsewhere: true },
        actor: { kind: 'user' },
        now: c.t.now(),
        chat: { conversationId: orchestrator.conversationId, environmentId: c.t.environmentId },
      }) as unknown as Record<string, unknown>,
    });
    expect(readRun((await c.t.store.read([id])).docs[0].body)?.mode).toBe('dynamic');
    await expect(c.control(id, 'stop', orchestrator)).rejects.toThrow(
      'You orchestrate this dynamic workflow: end it with dynamic_complete.',
    );
    // Another chat stops it as any run.
    expect(await c.control(id, 'stop')).toMatch(
      /stops once the computer driving it takes the change/,
    );
    await expect(c.control(crypto.randomUUID(), 'stop')).rejects.toThrow(
      'No run or saved workflow has that id. workflow_list lists them.',
    );
    await expect(c.control(id, 'cancel')).rejects.toThrow('Invalid workflow_control input');
  });
});
