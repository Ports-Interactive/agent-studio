import assert from 'node:assert/strict';
import { test } from 'node:test';
import { approve, checkCut, checkProposal, nativeSelection, selection } from './installed-approval.mjs';

test('native Plan requires authorized Codex and excludes every other test mode', () => {
  const consent = '--use-installed-login';
  const args = ['codex', consent, '--plan'];
  assert.deepEqual(nativeSelection(args), {
    provider: 'codex', plan: true, compact: false, structured: false, haiku: false, rewind: false,
  });
  for (const argv of [
    [], ['codex', '--plan'], ['gemini', consent, '--plan'], ['claude', consent, '--plan'],
    ['claude', consent, '--haiku', '--plan'], ['codex', consent, '--structured', '--compact'],
    ['gemini', consent, '--structured'], ['other', consent],
    ...['--haiku', '--compact', '--structured', '--plan', '--rewind', '--webkit', '--profile', 'prompt']
      .map((extra) => [...args, extra]),
  ]) assert.throws(() => nativeSelection(argv));
  assert.throws(() => selection(args));
  assert(nativeSelection(['claude', consent, '--compact', '--haiku']).compact);
  assert(nativeSelection(['claude', consent, '--haiku', '--structured']).structured);
  assert(nativeSelection(['codex', consent, '--structured']).structured);
});

test('live cut requires its own Codex mode and a continued native lineage without fallback', () => {
  const flag = '--use-installed-login';
  const mode = '--rewind';
  assert(nativeSelection(['codex', flag, mode]).rewind);
  for (const argv of [
    ['codex', mode], ['gemini', flag, mode], ['claude', flag, mode],
    ...[mode, '--structured', '--plan', '--compact'].map((v) => ['codex', flag, mode, v]),
  ]) assert.throws(() => nativeSelection(argv));
  const prompt = { id: 'a' };
  const kept = { id: 'b', runId: 'one' };
  const answer = { id: 'f', runId: 'three', blocks: [] };
  const original = { id: 'chat', messages: [prompt, kept, { id: 'c' }, { id: 'd', runId: 'two' }] };
  const revised = { id: 'chat', messages: [prompt, kept, { id: 'e' }, answer] };
  const first = { thread: 'initial', turn: 'a', run: 'one' };
  const second = { thread: 'new', turn: 'b', run: 'three' };
  const before = { id: 'initial', turns: [first] };
  const after = { id: 'new', ancestors: ['initial'], turns: [first, second] };
  const passes = (a, b) => Object.values(checkCut(original, before, a, b)).every(Boolean);
  assert(passes(revised, after));
  for (const patch of [
    { id: 'initial' }, { ancestors: [] }, { turns: [first] }, { turns: [second] },
    { turns: [first, { ...second, thread: 'other' }] },
  ]) assert(!passes(revised, { ...after, ...patch }));
  assert(!passes(original, after));
  assert(!passes({ ...revised, rewind: {} }, after));
  answer.blocks.push({ progress: { id: 'studio-session-rewound' } });
  assert(!passes(revised, after));
});

test('only a single complete exact verified proposal may reach Implement', () => {
  const step = 'Reply with exactly WILLOW123 and no other text.';
  const plan = { complete: true, text: step };
  const good = {
    role: 'assistant', status: 'complete', settings: { provider: 'codex', planMode: true },
    usage: { inputTokens: 55 }, proposedPlans: [plan],
  };
  const accepts = (proposal) => Object.values(checkProposal(proposal, step)).every(Boolean);
  assert(accepts(good));
  for (const change of [
    { role: 'user' }, { status: 'running' }, { usage: null }, { proposedPlans: [] },
    { settings: { provider: 'claude', planMode: true } }, { settings: { provider: 'codex' } },
    { proposedPlans: [plan, plan] }, { proposedPlans: [{ ...plan, complete: false }] },
    { proposedPlans: [{ ...plan, text: step + ' Or something else.' }] },
  ]) assert(!accepts({ ...good, ...change }));
});

const context = {
  provider: 'codex',
  chat: 'chat',
  fleet: { connections: [{ id: 'login', environmentId: 'private' }] },
  prompts: ['fixed', 'follow'],
  word: 'answer',
};
const first = {
  id: 'one',
  method: 'run',
  target: 'private',
  args: {
    connectionId: 'login',
    request: {
      runId: 'one',
      conversationId: 'chat',
      agent: { provider: 'codex', connectionId: 'login' },
      messages: [{ role: 'user', text: 'fixed' }],
    },
  },
};
const second = structuredClone(first);
second.id = second.args.request.runId = 'two';
second.args.request.lastReply = { runId: 'one' };
second.args.request.messages.push(
  { role: 'assistant', text: 'answer' },
  { role: 'user', text: 'follow' },
);

test('installed login requires consent and accepts no path, account or relay override', () => {
  const consent = '--use-installed-login';
  for (const name of ['codex', 'claude', 'gemini']) {
    assert.deepEqual(selection([name, consent]), { provider: name, webkit: false });
    assert.deepEqual(selection([name, consent, '--webkit']), { provider: name, webkit: true });
  }
  assert.deepEqual(selection(['claude', consent, '--haiku', '--webkit']), {
    provider: 'claude',
    webkit: true,
    haiku: true,
  });
  for (const args of [
    ['gemini', consent, '--haiku'],
    ['claude', consent, '--haiku', '--haiku'],
    ['claude', consent, '--webkit', '--webkit'],
    [],
    ['codex'],
    ['codex', '--use'],
    ['alternate', consent],
    ['codex', consent, '--profile'],
    ['codex', consent, '--webkit', '--other'],
  ])
    assert.throws(() => selection(args));
});

test('the phone may only request the two fixed turns in one Standalone chat', () => {
  assert.equal(approve(first, context, []), 'first');
  assert.throws(() => approve(first, { ...context, model: 'haiku' }, []));
  const plan = structuredClone(first);
  plan.args.request.agent.planMode = true;
  assert.throws(() => approve(plan, context, []));
  assert.equal(approve(second, context, ['one']), 'second');
  assert.throws(() => approve(first, context, ['one']));
  assert.throws(() => approve(second, context, []));
  assert.throws(() => approve(second, context, ['another']));
  assert.throws(() => approve(second, context, ['zero', 'one']));
  for (const change of [
    (j) => (j.method = 'command'),
    (j) => (j.target = 'another'),
    (j) => (j.id = 'duplicate'),
    (j, a) => (a.connectionId = 'other'),
    (j, a, r) => (r.agent.provider = 'gemini'),
    (j, a, r) => (r.agent.connectionId = 'other'),
    (j, a, r) => (r.conversationId = 'other'),
    (j, a, r) => (r.agent.instructions = 'run'),
    (j, a, r) => (r.agent.model = 'different'),
    (j, a, r) => (r.nativeSession = 'other'),
    (j, a, r) => (r.location = { path: 'other' }),
    (j, a, r) => (r.mission = {}),
    (j, a, r) => (r.compact = true),
    (j, a, r) => (r.accountSwitch = true),
    (j, a, r) => (r.messages.at(-1).text = 'another task'),
    (j, a, r) => (r.messages[0].skills = ['unknown']),
    (j, a, r) => r.messages.push({}),
  ]) {
    for (const [source, prior] of [
      [first, []],
      [second, ['one']],
    ]) {
      const j = structuredClone(source);
      change(j, j.args, j.args.request);
      assert.throws(() => approve(j, context, prior));
    }
  }
});
