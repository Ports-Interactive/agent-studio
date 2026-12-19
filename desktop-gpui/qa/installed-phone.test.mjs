import assert from 'node:assert/strict';
import { test } from 'node:test';
import { approve, selection } from './installed-approval.mjs';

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
