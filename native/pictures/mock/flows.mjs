// The workflows of the design's sample world as the app keeps them: each a document of the store, with its runs as
// they went. What the page says of a step that the app has no such thing for is said the nearest way: a command that
// ends with another code fails, so what comes after it looks at what it printed.
import { registerHooks } from 'node:module';

// The app's own modules name each other without an extension, as its bundler takes them.
registerHooks({
  resolve(name, context, next) {
    try {
      return next(name, context);
    } catch (error) {
      if (!name.startsWith('.')) throw error;
      return next(`${name}.ts`, context);
    }
  },
});
const { arrangeSteps } = await import('../../../src/lib/workflow-layout.ts');
const { readDefinition, readRun, summarize } = await import('../../../src/lib/workflow-model.ts');

const KIND = { if: 'condition', values: 'set', flow: 'workflow' };
const PORT = { condition: { yes: 'true', no: 'false' }, loop: { each: 'each', done: 'done' }, confirm: { yes: 'approved', no: 'rejected' } };
const TYPE = { Text: { type: 'string' }, 'Long text': { type: 'string' }, Number: { type: 'number' }, 'Yes or no': { type: 'boolean' }, List: { type: 'array', items: { type: 'string' } } };
const SECONDS = { '5 minutes': 300, '30 minutes': 1800, '2 hours': 7200, Never: 0 };
const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];
const slug = (name) => name.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '');

/** The documents of `world.FLOWS` and the chats of their steps, with what `at` tells of the world around them. */
export function flowsOf(world, { id, iso, now, timeOf, location, environment, settings, provider, level, model }) {
  const docs = [];
  const events = {};
  const conversations = [];
  const user = { kind: 'user', environmentId: environment('win') };
  const when = (text) => {
    const [, month, day] = /^([A-Za-z]{3}) (\d+)/.exec(text) ?? [];
    const at = timeOf(text, now);
    if (!month || !MONTHS.includes(month.toLowerCase())) return at;
    const date = new Date(at);
    date.setMonth(MONTHS.indexOf(month.toLowerCase()), +day);
    return date.getTime();
  };

  for (const flow of world.FLOWS) {
    const keys = new Map(flow.nodes.map((node) => [node.id, node.k === 'start' ? 'start' : slug(node.name)]));
    /** Where a value of the page comes from here. */
    const path = (ref) => {
      const [from, name] = ref.split('.');
      const node = flow.nodes.find((own) => own.id === from);
      const key = keys.get(from);
      if (node.k === 'start') return { hand: `input.${name}`, hook: 'trigger.json', time: 'now' }[node.set.by];
      if (node.k === 'loop') return name === 'item' ? 'item' : `${key}.output`;
      if (node.k === 'agent' && name !== 'reply') return `${key}.json.${name}`;
      return `${key}.output`;
    };
    const text = (own) => String(own ?? '').replace(/\{\{([\w.]+)\}\}/g, (_, ref) => `{{${path(ref)}}}`);
    const who = (set) => ({ provider: provider(set.m), connectionId: '', model: model(set.m), reasoning: level(set.lvl ?? 'High'), ...(set.p !== undefined && location(set.p) ? { location: location(set.p) } : {}) });
    const config = (node) => {
      const set = node.set;
      switch (node.k) {
        case 'start':
          if (set.by === 'time') return { trigger: 'schedule', overlap: flow.still === 'skip' ? 'skip' : 'parallel', schedules: [{ id: 'daily', enabled: true, every: 'weeks', interval: 1, at: set.at, days: [1, 2, 3, 4, 5], timezone: 'America/Sao_Paulo', since: iso(now - 30 * 86400e3) }] };
          if (set.by === 'hook') return { trigger: 'webhook', overlap: 'queue', webhook: { secret: set.secret, signing: 'sample' } };
          return { trigger: 'manual', inputs: set.asks.map((own) => ({ name: own.id, label: own.name, default: own.first, multiline: own.kind === 'Long text' })) };
        case 'agent':
          return {
            ...who(set), prompt: text(set.say), chat: set.again === 'same' ? 'continue' : 'new', json: set.gives === 'fields',
            schema: set.gives === 'fields' ? JSON.stringify({ type: 'object', properties: Object.fromEntries(set.fields.map((own) => [own.id, { ...TYPE[own.kind], title: own.name }])), required: set.fields.map((own) => own.id), additionalProperties: false }, null, 2) : '',
          };
        case 'message': return { target: 'step', step: keys.get(set.to), text: text(set.say), mode: set.how, wait: set.wait };
        case 'command': return { shell: set.shell, script: set.script, timeout: SECONDS[set.stop] ?? 0, params: {}, location: location(set.p) };
        case 'if': return set.op === 'is' ? { left: text(`{{${set.left}}}`), op: 'notContains', right: 'failed', ignoreCase: true } : { left: text(`{{${set.left}}}`), op: 'contains', right: set.right, ignoreCase: true };
        case 'loop': return { items: text(`{{${set.items}}}`), parallel: true };
        case 'ask': return { header: '', question: text(set.ask), choices: set.choices, multiple: false };
        case 'confirm': return { header: '', question: text(set.ask), approve: set.yes, reject: set.no };
        case 'notify': return { title: text(set.title), text: text(set.text) };
        default: return {};
      }
    };
    const edges = flow.lines.map(([source, target, way], at) => {
      const kind = flow.nodes.find((own) => own.id === source).k;
      const port = PORT[KIND[kind] ?? kind]?.[way] ?? 'out';
      return { id: `e${at + 1}`, source, sourcePort: port, target };
    });
    const steps = flow.nodes.map((node) => ({
      id: node.id, key: keys.get(node.id), type: KIND[node.k] ?? node.k, title: node.name, position: { x: 0, y: 0 }, config: config(node), onError: 'stop', retries: 0, retryDelay: 0, notes: '',
    }));
    const place = arrangeSteps(steps, edges);
    const nodes = steps.map((own) => ({ ...own, position: place.get(own.id) ?? own.position }));
    const graph = { nodes, edges };
    const flowId = id(`flow ${flow.id}`);
    const keep = (name, kind, body, updatedAt, told = []) => {
      const read = kind === 'run' ? readRun(body) : readDefinition(body);
      if (!read) throw new Error(`the store does not read ${name}`);
      const whole = { id: id(`flow ${name}`), kind, revision: 3, seq: told?.length ?? 0, updatedAt, body };
      docs.push({ ...whole, ...summarize(whole) });
      if (kind === 'run') events[whole.id] = told;
      return whole.id;
    };
    const driver = { preferred: environment(flow.on), elsewhere: false };
    if (!flow.dynamic)
      keep(flow.id, 'definition', {
        name: flow.name, description: flow.about, graph, runsOn: environment(flow.on), elsewhere: false,
        // The lists have the newest first, in the order the page has them.
        createdAt: iso(now - (world.FLOWS.indexOf(flow) + 1) * 1000), updatedAt: iso(now - 86400e3), createdBy: user, updatedBy: user,
      }, iso(now - 86400e3));

    for (const [index, run] of flow.runs.entries()) {
      const name = `${flow.id} ${run.id}`;
      const began = when(run.at);
      const base = {
        title: flow.name, detail: run.why ?? '', createdAt: iso(began), startedAt: iso(began), driver, questions: [], notes: [], commands: [], handled: [], tasks: [], agents: [], activations: [], sessions: [], timers: [], inbox: [], children: [], alerts: [],
        status: { work: 'running', needs: 'running', held: 'paused', done: 'completed', bad: 'failed' }[run.state],
        createdBy: run.by ? { kind: 'agent', conversationId: id(run.by), title: '' } : flow.nodes[0].set?.by === 'time' ? { kind: 'schedule', scheduleId: 'daily' } : flow.nodes[0].set?.by === 'hook' ? { kind: 'trigger', nodeId: 'n1', trigger: 'webhook' } : user,
      };
      if (flow.dynamic) {
        const agent = (own, role, m, status, more = {}) => ({ conversationId: id(`flow chat ${name} ${own}`), revision: 1, role, title: own, environmentId: environment(flow.on), provider: provider(m), model: model(m), reasoning: 'max', status, after: [], startedAt: iso(began + 20e3), ...more });
        const tasks = flow.nodes.filter((own) => own.k === 'task');
        const did = (own) => run.log.find((entry) => entry.id === own.id);
        const chat = (own, m, said, status) => conversations.push({
          id: id(`flow chat ${name} ${own}`), title: own, titleStatus: 'generated', settings: settings({ m, a: 'a1', lvl: 'Max' }), location: location(flow.goal.lead.p), createdAt: iso(began), updatedAt: iso(now - 60e3),
          messages: [
            { id: id(`flow chat ${name} ${own} asked`), role: 'user', sentBy: 'workflow', blocks: [{ type: 'markdown', text: own === 'Lead' ? flow.goal.say : `Answer ${own}.` }], status: 'complete', createdAt: iso(began) },
            { id: id(`flow chat ${name} ${own} said`), role: 'assistant', runId: id(`flow chat ${name} ${own} run`), settings: settings({ m, a: 'a1', lvl: 'Max' }), modelName: world.MODELS[m].name, blocks: [{ type: 'markdown', text: said }], status, createdAt: iso(began + 30e3), ...(status === 'complete' ? { durationMs: 412_000 } : {}) },
          ],
        });
        chat('Lead', flow.goal.lead.m, 'Four issues are open. Three are answered at once, the last as soon as one is free.', 'complete');
        for (const own of tasks) if (did(own) || run.now === own.id) chat(own.name, own.set.m, did(own)?.out.reply ?? 'Reading what was asked.', did(own) ? 'complete' : 'running');
        keep(name, 'run', {
          ...base, mode: 'dynamic', updatedAt: iso(now - 60e3), inputs: {}, graph: { nodes: [], edges: [] },
          mission: { text: `${flow.goal.say}\n\n${flow.goal.done.map((own) => `- ${own}`).join('\n')}`, location: location(flow.goal.lead.p), orchestrator: who(flow.goal.lead), workers: { provider: provider(flow.goal.hands[0]), model: model(flow.goal.hands[0]) } },
          tasks: tasks.map((own) => ({ id: own.id, revision: 1, title: own.name, description: '', status: did(own) ? 'done' : run.now === own.id ? 'running' : 'planned', dependsOn: [], phase: '', result: did(own)?.out.reply ?? '', createdAt: iso(began), updatedAt: iso(began + 412e3) })),
          agents: [
            agent('Lead', 'orchestrator', flow.goal.lead.m, 'running'),
            ...tasks.flatMap((own) => (did(own) ? [agent(own.name, 'worker', own.set.m, 'done', { taskId: own.id, endedAt: iso(began + 432e3) })] : run.now === own.id ? [agent(own.name, 'worker', own.set.m, 'running', { taskId: own.id, startedAt: iso(now - 95e3) })] : [])),
          ],
          sessions: [{ conversationId: id(`flow chat ${name} Lead`), environmentId: environment(flow.on), startedAt: iso(began), reason: 'start', turns: 4, failures: 0 }],
        }, iso(now - 60e3), [
          { seq: 1, at: iso(began), kind: 'driver', text: 'Runs on Desktop' },
          { seq: 2, at: iso(began + 40e3), kind: 'plan', text: '4 tasks planned' },
          { seq: 3, at: iso(began + 50e3), kind: 'agent', text: 'Issue 31 started', conversationId: id(`flow chat ${name} Issue 31`) },
          { seq: 4, at: iso(began + 432e3), kind: 'agent', text: 'Issue 31 finished', conversationId: id(`flow chat ${name} Issue 31`), messageId: id(`flow chat ${name} Issue 31 said`) },
          { seq: 5, at: iso(now - 95e3), kind: 'agent', text: 'Issue 33 started', conversationId: id(`flow chat ${name} Issue 33`) },
        ]);
        continue;
      }
      const activations = [];
      const agents = [];
      let at = began;
      let within = '';
      const entries = [...run.log];
      const asked = { ...Object.fromEntries((flow.nodes[0].set.asks ?? []).map((own) => [own.id, own.first])), ...(entries[0]?.out ?? {}), ...(run.asked ?? {}) };
      const add = (nodeId, status, more = {}, took = 0) => {
        const own = { id: id(`flow step ${name} ${activations.length}`), revision: 1, nodeId, scope: within, status, attempts: 1, createdAt: iso(at), startedAt: iso(at), ...more };
        at += Math.round(took * 1000);
        if (['done', 'failed'].includes(status)) own.endedAt = iso(at);
        activations.push(own);
        return own;
      };
      for (const entry of entries) {
        const node = flow.nodes.find((own) => own.id === entry.id);
        const kind = KIND[node.k] ?? node.k;
        const out = entry.out ?? {};
        const said = { command: out.out, agent: out.reply, message: out.reply, ask: out.choice, loop: out.all }[node.k];
        const fields = node.set.fields ? Object.fromEntries(node.set.fields.map((own) => [own.id, out[own.id]])) : undefined;
        if (node.k === 'if') within = '';
        const own = add(node.id, 'done', { output: { port: PORT[kind]?.[entry.way] ?? 'out', ...(said === undefined ? {} : { text: said }), ...(fields ? { json: fields } : {}) } }, entry.took);
        if (node.k === 'loop') {
          const items = activations.at(-2).output.text.split('\n');
          own.loop = { items, next: items.length, done: items.length, outputs: String(out.all).split('\n'), parallel: true, finished: items.map((_, one) => one) };
          within = `${own.id}#${items.length - 1}`;
        }
        // The chats of the newest runs are there to be opened.
        if (/^(agent|message)$/.test(node.k) && index < 2) {
          const of = node.k === 'message' ? node.set.to : node.id;
          const chat = id(`flow chat ${name} ${of}`);
          own.conversationId = chat;
          if (node.k === 'agent') {
            agents.push({ conversationId: chat, revision: 1, role: 'step', title: node.name, activationId: own.id, environmentId: environment(flow.on), provider: provider(node.set.m), model: model(node.set.m), reasoning: 'max', status: 'done', after: [], startedAt: own.startedAt, endedAt: own.endedAt });
            conversations.push({
              id: chat, title: node.name, titleStatus: 'generated', settings: settings({ ...node.set, a: 'a1' }), location: location(node.set.p), createdAt: own.startedAt, updatedAt: own.endedAt,
              messages: [
                { id: id(`${name} ${of} asked`), role: 'user', sentBy: 'workflow', blocks: [{ type: 'markdown', text: node.set.say.replace(/\{\{[\w.]+\}\}/g, '…') }], status: 'complete', createdAt: own.startedAt },
                { id: id(`${name} ${of} said`), role: 'assistant', runId: id(`${name} ${of} run`), settings: settings({ ...node.set, a: 'a1' }), modelName: world.MODELS[node.set.m].name, blocks: [{ type: 'markdown', text: out.reply }], status: 'complete', createdAt: own.startedAt, durationMs: Math.round(entry.took * 1000) },
              ],
            });
          }
        }
      }
      const questions = [];
      const waits = flow.nodes.find((own) => own.id === run.now);
      if (run.state === 'needs' && waits) {
        const fill = (own) => own.replace(/\{\{([\w.]+)\}\}/g, (_, ref) => {
          const [from, key] = ref.split('.');
          return from === 'n1' ? asked[key] : entries.findLast((entry) => entry.id === from)?.out[key] ?? '…';
        });
        const own = add(waits.id, 'waiting', { waitFor: 'question', wait: 'Waiting for approval', questionId: id(`flow question ${name}`) });
        const label = (text_) => ({ label: text_, description: '' });
        questions.push({ id: own.questionId, revision: 0, status: 'pending', source: 'step', activationId: own.id, confirm: { approve: waits.set.yes, reject: waits.set.no }, createdAt: own.startedAt, questions: [{ id: 'answer', header: '', question: fill(waits.set.ask), options: [label(waits.set.yes), label(waits.set.no)], multiSelect: false }] });
      }
      if (run.state === 'bad' && waits) add(waits.id, 'failed', { error: run.why ?? 'It ended with an error.' }, 20);
      const active = /work|needs|held/.test(run.state);
      const ended = active ? undefined : iso(began + run.long * 1000);
      keep(name, 'run', {
        ...base, mode: 'static', updatedAt: iso(at), ...(ended ? { endedAt: ended } : {}), definition: { id: flowId, revision: 3, name: flow.name }, graph, activations, agents, questions,
        inputs: flow.nodes[0].set.by === 'hand' ? asked : {},
        trigger: { nodeId: 'n1', kind: { hand: 'manual', time: 'schedule', hook: 'webhook' }[flow.nodes[0].set.by], text: '', ...(flow.nodes[0].set.by === 'hook' ? { payload: entries[0]?.out.body } : {}) },
      }, iso(at), [{ seq: 1, at: iso(began), kind: 'driver', text: 'Runs on Desktop' }]);
    }
  }
  const active = docs.filter((own) => own.kind === 'run' && /running|paused/.test(own.status));
  const missions = Object.fromEntries(active.filter((own) => own.mode === 'dynamic').map((own) => [own.chat, own.id]));
  return {
    conversations,
    answers: {
      app_runs_workflows: true,
      workflows_state: { mode: 'local', standIn: false, revision: 40, error: '', memoryError: '', watches: {}, driving: active.map((own) => own.id), running: active.length, missions, own: [], looked: true, unheard: {} },
      workflow_store: { store: 'local', ok: true, revision: 40, now, docs, events, removed: [], leases: Object.fromEntries(active.map((own) => [own.id, { holder: environment('win'), expiresAt: now + 60e3 }])) },
    },
    ids: Object.fromEntries(world.FLOWS.map((own) => [own.id, id(own.dynamic ? `flow ${own.id} ${own.runs[0].id}` : `flow ${own.id}`)])),
    runs: Object.fromEntries(world.FLOWS.flatMap((own) => own.runs.map((run) => [`${own.id}/${run.id}`, id(`flow ${own.id} ${run.id}`)]))),
  };
}
