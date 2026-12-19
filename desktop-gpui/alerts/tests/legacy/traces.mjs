// Pure 1.x reducers. No transport, persistence, provider or notification API.
// Only fill in the extension for relative imports TypeScript leaves to Vite.
import { registerHooks } from 'node:module';
import { extname } from 'node:path';
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.endsWith('.ts') && specifier.startsWith('./') && !extname(specifier))
      return next(specifier + '.ts', context);
    return next(specifier, context);
  },
});
const lib = (name) => import('../../../../src/lib/' + name + '.ts');
const { createDesktopNotificationTracker } = await lib('desktop-notifications');
const { createFinishedChatTracker } = await lib('finished-chats');
const { listedPendingCount, quietRun } = await lib('comparisons');
const NOW = 1755555555000;
const iso = (ms = 0) => new Date(NOW + ms).toISOString();
const id = (n) => '631a6c0c-4a17-42b5-9828-' + String(n).padStart(12, '0');
const reply = (index, extra = {}) => ({
  id: id(index + 100),
  runId: id(index + 200),
  createdAt: iso(),
  role: 'assistant',
  status: 'running',
  blocks: [],
  ...extra,
});
const chat = (index, extra = {}) => ({
  id: id(index),
  title: '  Inspect\n the  report  ',
  createdAt: iso(),
  updatedAt: iso(),
  settings: { provider: 'codex', reasoning: 'medium', model: 'fixture', instructions: '' },
  messages: [reply(index, extra)],
});
const md = (text) => ({ type: 'markdown', text });
const progress = (n) => ({
  type: 'activity',
  text: 'Progress **' + n + '**.',
  progress: { id: id(n), revision: 1 },
});
const ask = (n) => ({
  id: id(n),
  status: 'pending',
  questions: [{ question: 'Choose **' + n + '**.' }],
});
const tool = (name, extra = {}) => ({
  type: 'activity',
  text: 'Tool',
  tool: { id: id(8), name, ...extra },
});
const traces = [];
function trace(label, make) {
  let now = NOW;
  const notices = createDesktopNotificationTracker(() => now);
  const dots = createFinishedChatTracker(() => now);
  const changes = [];
  let unread = {};
  const add = (
    chats,
    {
      monitored = [],
      checking = [],
      hidden = [],
      assistants = [],
      open = null,
      foreground = false,
      comparisons = [],
      single = false,
      jobs = {},
      at = changes.length * 100,
    } = {},
  ) => {
    now = NOW + at;
    const keeps = (chat) => (checking.includes(chat) ? undefined : monitored.includes(chat));
    const held = new Set([...checking, ...monitored]);
    const pending = listedPendingCount(
      chats,
      comparisons,
      new Set(hidden),
      new Map(Object.entries(jobs)),
      held,
      now,
    );
    unread = dots(chats, unread, open, keeps);
    if (open) delete unread[open];
    const group = comparisons.find((g) => g.runs[0].conversationId === open);
    const together = single ? [] : (group?.runs.map((r) => r.conversationId) ?? []);
    const alerts = notices({ conversations: chats }, keeps).filter((notice) => {
      const id = notice.conversationId;
      if (foreground && (id === open || together.includes(id))) return false;
      if (hidden.includes(id) && !assistants.includes(id)) return false;
      return (
        notice.kind === 'attention' ||
        (!hidden.includes(id) && !quietRun(id, chats, comparisons, held))
      );
    });
    changes.push(
      structuredClone({
        chats,
        now,
        open,
        foreground,
        single,
        monitored,
        checking,
        hidden,
        assistants,
        comparisons,
        jobs,
        expected: { unread, pending, alerts },
      }),
    );
  };
  make(add);
  traces.push({ label, start: NOW, changes });
}

for (const status of ['error', 'cancelled', 'complete']) {
  for (const active of ['elsewhere', 'front', 'blurred', 'hidden', 'assistant']) {
    trace(status + ' ' + active, (add) => {
      const open = ['front', 'blurred'].includes(active) ? id(1) : null;
      const hidden = ['hidden', 'assistant'].includes(active) ? [id(1)] : [];
      const signals = {
        open,
        foreground: active === 'front',
        hidden,
        assistants: active === 'assistant' ? hidden : [],
      };
      const c = chat(1),
        m = c.messages[0];
      add([c], signals);
      m.blocks = [progress(1), progress(2)];
      m.interim = [1, 2].map((n) => ({ id: id(n), at: iso() }));
      add([c], signals);
      m.questions = [ask(4), ask(5)];
      m.elicitations = [{ id: id(6), status: 'pending', serverName: 'Fixture only' }];
      add([c], signals);
      for (const q of [...m.questions, ...m.elicitations]) q.status = 'answered';
      m.status = status;
      if (status === 'error') m.error = 'Error: Error: Check input.';
      add([c], signals);
      add([c], { open: c.id });
      add([c]);
      add([]);
    });
  }
}
for (const resolved of [true, false]) {
  trace('question grace ' + resolved, (add) => {
    const c = chat(1),
      m = c.messages[0];
    add([c]);
    m.blocks = [tool('request_user_input', { parentId: id(8) })];
    add([c]);
    m.blocks.push(tool('protocol/tools:studio.request_user_input_async'));
    add([c], { at: 500 });
    add([c], { at: 5499 });
    if (resolved) m.questions = [ask(5)];
    add([c], { at: 5500 });
    m.questions = [ask(5), ask(6)];
    add([c], { at: 6200 });
  });
}
for (const move of ['release', 'archive', 'restart', 'fail']) {
  trace('monitor ' + move, (add) => {
    const c = chat(1);
    add([c]);
    c.messages.at(-1).status = 'complete';
    add([c], { checking: [c.id] });
    add([c], { monitored: [c.id] });
    if (move === 'archive') {
      c.archived = true;
      c.updatedAt = iso(300);
    }
    if (move === 'fail') c.messages.push(reply(2, { status: 'error', error: 'Failed.' }));
    if (move === 'restart') c.messages.push(reply(2));
    add([c], { monitored: move === 'fail' ? [c.id] : [] });
    add([c]);
  });
}
for (const single of [false, true]) {
  trace('comparison ' + single, (add) => {
    const a = chat(1),
      b = chat(2),
      group = [{ id: id(10), runs: [{ conversationId: a.id }, { conversationId: b.id }] }];
    const signals = { comparisons: group, open: a.id, foreground: true, single };
    const both = [a, b];
    add(both, signals);
    b.messages[0].questions = [ask(5)];
    add(both, signals);
    a.messages[0].status = 'complete';
    add(both, signals);
    b.messages[0].questions[0].status = 'answered';
    b.messages[0].status = 'complete';
    add(both, signals);
  });
}
trace('recent remote checkpoint, idle compaction and progress', (add) => {
  const c = chat(1, { status: 'complete' });
  add([c]);
  const m = reply(3, { blocks: [progress(20), progress(21), progress(22)] });
  c.messages.push(m);
  add([c], { at: 300 });
  m.interim = [
    { id: id(20), at: iso(-600000) },
    { id: id(21), at: iso(400) },
    { id: id(22), at: iso(60500) },
  ];
  add([c], { at: 500 });
  m.status = 'complete';
  add([c], { at: 590 });
  c.messages.push(reply(4, { idleCompact: true }));
  add([c], { at: 620 });
  c.messages.at(-1).status = 'complete';
  add([c], { at: 670 });
  add([chat(10, { status: 'complete', createdAt: iso(-60_001) })], { at: 2 * 86400000 });
});
trace('job status and cancelled continuation reset', (add) => {
  const c = chat(1),
    m = c.messages[0];
  for (const status of ['running', 'waiting', 'cancelled', 'error', 'complete'])
    add([c], { jobs: { [m.runId]: status }, monitored: [c.id] });
  m.status = 'error';
  m.usageLimit = { revision: 1, text: 'Limit reached.' };
  m.autoContinue = { at: iso(80_000), off: true, changedAt: iso(501) };
  add([c], { at: 502 });
  add([c], { at: 19_999 });
  add([c], { at: 20_000 });
  delete m.autoContinue.at;
  add([c], { at: 30_000 });
});
trace('titles and previews', (add) => {
  add([]);
  const contents = [
    '# Header\n\nFinished [one](https://example.invalid) and **two**.',
    '\u0060\u0060\u0060sh\necho test\n\u0060\u0060\u0060\nDone.',
    'Edit \u0060title\u0060 &amp; synchronize.',
    '<!-- hidden -->\nNotebook\n\n> check **again**',
    '👋🏽'.repeat(210),
    '',
  ];
  for (const body of contents) {
    const c = chat(20 + contents.indexOf(body), {
      status: 'complete',
      blocks: [md(body)],
      proposedPlans: [{ text: 'Latest **plan**.' }],
    });
    add([c]);
  }
});
process.stdout.write(JSON.stringify(traces));
