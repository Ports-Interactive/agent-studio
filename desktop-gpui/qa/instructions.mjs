import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { scroller } from './scroll.mjs';

const schema =
  '{ "type": "object", "properties":{"answer":{"type":"string"},"count":{"type":"integer"}},"required":["answer","count"],"additionalProperties":false }';
const output = { answer: '[a](https://example.invalid) <!-- files:test -->', count: 3 };

// The same controls on Windows and each paired viewer. No mutation of the
// workspace, shortcuts around the transport, or direct calls into GPUI.
export async function instructions(driver) {
  const { press, until, state, saved, shot, raw, input, send, page, name, profile } = driver;
  const shared = 'Shared orchard guidance for ' + name;
  const local = 'Orchard rules for ' + name;
  const records = (provider, id) =>
    readFileSync(join(profile, 'profiles', provider, id, 'fixture.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  const poll = async (get, description) => {
    const deadline = Date.now() + 25000;
    for (;;) {
      const value = get();
      if (value) return value;
      assert(Date.now() < deadline, description);
      await pause(80);
    }
  };
  const savedText = (key, expected) => poll(() => saved().meta[key] === expected, 'Sync ' + key);
  const visit = async (target) => {
    if (page) {
      await press('open-nav');
      await until((s) => s.drawer && s.controls.settings, 'Open sidebar');
    }
    await press('settings');
    await until((s) => s.page === target && !s.drawer, 'Visit ' + target);
  };
  const show = async (id, panel = false) => {
    const read = () =>
      until((s) => s.controls[id] && (!panel || s.controls['panel-scroll']), 'Find ' + id);
    const start = Date.now();
    for (;;) {
      const s = await read();
      const [x, y, , height] = s.controls[id];
      const [, top, , span] = panel ? s.controls['panel-scroll'] : [0, 62, 0, s.height - 75];
      const center = y + height / 2;
      if (center > top + 9 && center < top + span - 9) return;
      assert(Date.now() - start < 19000, 'Reach ' + id + ' at ' + center);
      // Use the field margin so a long multi-line editor keeps its own position.
      const outside = panel ? s.controls['panel-scroll'][0] + 2 : Math.max(9, x - 8);
      const geom = () => ({ controls: { gutter: [outside, top + 6, 2, span - 12] } });
      await scroller({ state: geom, page, input }, 'gutter')(center - top - span / 2);
    }
  };
  const tap = async (id, panel = false) => {
    await show(id, panel);
    await press(id);
  };
  const key = async (k) =>
    page ? page.keyboard.press(k === 'selectall' ? 'Control+a' : 'Backspace') : input(k);
  const change = async (id, value, panel = false) => {
    await tap(id, panel);
    await pause(140);
    await key('selectall');
    if (value) await raw(value);
    else await key('backspace');
    await pause(175);
  };
  const write = async (provider, value) => {
    await change(provider + '-text', value);
    await until((s) => s.instructions[provider].dirty, 'Dirty ' + provider);
    await tap(provider + '-save');
    await until(
      (s) => !s.saving && s.instructions[provider].saved && !s.instructions[provider].dirty,
      'Save ' + provider,
    );
    await savedText(provider + 'Instructions', value);
  };
  const reset = async (provider) => {
    await tap(provider + '-reset');
    await until((s) => !s.saving && !s.instructions[provider].busy, 'Reset ' + provider);
    await savedText(provider + 'Instructions', undefined);
  };
  const select = async (provider) => {
    const fleet = saved().meta.fleet;
    const account = fleet.accounts.find(
      (a) => a.provider === provider && (provider !== 'codex' || a.name === 'Codex QA'),
    );
    const id = fleet.connections.find((c) => c.accountId === account.id).id;
    await press('location-2');
    await until((s) => s.composition.agentOpen && s.controls['agent-' + id], 'Find ' + provider);
    await press('agent-' + id);
    await until(
      (s) => !s.composition.agentOpen && s.provider === provider && s.models > 0 && !s.saving,
      'Use ' + provider,
    );
    return id;
  };
  const edit = async (provider) => {
    if (page) await press('conversation-actions');
    await press('chat-settings');
    const frame = await until(
      (s) =>
        s.panel && s.instructions.dialog?.provider === provider && s.controls['instruction-text'],
      'Edit instructions',
    );
    for (const item of ['fallback-model', 'thinking-tokens'])
      assert.equal(!!frame.controls[item], provider === 'claude');
    assert.equal(!!frame.controls['output-schema'], provider !== 'gemini');
  };
  const validate = (index, error) =>
    until(
      (s) => s.instructions.dialog?.errors[index] === error,
      'Validate field ' + index + ' error ' + error,
    );
  const save = async () => {
    await until((s) => s.instructions.dialog?.valid, 'Save enabled');
    await tap('save-panel', true);
    await until((s) => !s.panel && !s.saving && !s.instructions.dialog, 'Save chat settings');
  };
  const newChat = async () => {
    await press(page ? 'mobile-new' : 'nav-add');
    await until((s) => !s.messages && !s.draft && s.models > 0, 'New draft');
  };
  const find = (prompt) => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
  const turn = async (prompt, result = 'complete') => {
    await send(prompt);
    await until(
      (s) => !s.saving && s.messages === 2 && s.outcome === result,
      'Provider result ' + result,
    );
    return poll(
      () => find(prompt)?.messages[1]?.status === result && find(prompt),
      'Host persisted ' + result,
    );
  };
  await visit('Settings');
  await write('claude', '');
  await shot('instructions-off');
  await reset('claude');
  await write('codex', shared);
  await shot('instructions-shared');
  await visit('Chats');
  if ((await state()).messages) await newChat();
  await select('gemini');
  await edit('gemini');
  await change('instruction-text', 'Discard this', true);
  await tap('cancel', true);
  await until((s) => !s.panel, 'Cancel without applying');
  const codex = await select('codex');
  await edit('codex');
  await change('instruction-text', local, true);
  await change('output-schema', '{"type":"array"}', true);
  await validate(0, true);
  await tap('save-panel', true);
  assert((await state()).panel, 'Invalid schema cannot close');
  await shot('instructions-schema-error');
  await change('output-schema', '  ' + schema + '  ', true);
  await validate(0, false);
  await shot('instructions-schema');
  await save();
  const prompt = '[schema-ok] ' + name;
  const good = await turn(prompt);
  assert.equal(good.settings.outputSchema, schema);
  assert.equal(good.settings.instructions, local);
  assert.equal(good.messages[1].settings.outputSchema, schema);
  const body = good.messages[1].blocks.find((b) => b.type === 'markdown').text;
  assert.deepEqual(JSON.parse(body), output);
  const final = await until(
    (s) => s.controls['structured-output'] && s.controls['copy-code'],
    'Literal JSON with Copy',
  );
  assert(!final.controls['run-code'] && !final.viewer.visible);
  await shot('instructions-answer');
  if (profile) {
    const calls = records('codex', codex);
    assert(
      calls.some((c) => c.method === 'thread/start' && c.workspaceGuidance),
      'Codex receives shared instructions',
    );
    assert(
      calls.some((c) => c.method === 'turn/start' && c.testSchema && c.chatGuidance),
      'Codex receives schema and per-chat instructions',
    );
  }
  await send('[schema-fail] ' + name);
  await until(
    (s) => s.messages === 4 && s.outcome === 'error' && !s.saving,
    'Reject non-object output',
  );
  await poll(() => find(prompt)?.messages[3]?.status === 'error', 'Save failed schema turn');
  assert.match(find(prompt).messages[3].error, /structured JSON object/);
  assert(!(await state()).viewer.visible);
  await shot('instructions-invalid-response');
  await edit('codex');
  await change('output-schema', '', true);
  await change('instruction-text', 'Revised ' + name, true);
  await save();
  const updated = await poll(
    () => find(prompt)?.settings.instructions === 'Revised ' + name && find(prompt),
    'Save revision',
  );
  assert(!updated.settings.outputSchema);
  assert.equal(updated.messages[1].settings.outputSchema, schema);
  assert.equal(updated.messages[1].settings.instructions, local);
  await send('Recover ' + name);
  await until(
    (s) => s.messages === 6 && s.outcome === 'complete' && !s.saving,
    'Unstructured follow-up',
  );
  await newChat();
  const claude = await select('claude');
  await edit('claude');
  await change('fallback-model', 'sonnet,sonnet', true);
  await validate(1, true);
  await change('thinking-tokens', '-1', true);
  await validate(2, true);
  await shot('instructions-claude-error');
  await change('fallback-model', 'sonnet, haiku', true);
  await validate(1, false);
  await change('thinking-tokens', '0', true);
  await validate(2, false);
  await save();
  const chat = await turn('Claude orchard ' + name);
  assert.equal(chat.messages[1].settings.fallbackModel, 'sonnet,haiku');
  assert.equal(chat.messages[1].settings.maxThinkingTokens, 0);
  assert(!chat.settings.outputSchema);
  if (profile) {
    const calls = records('claude', claude);
    assert(
      calls.some((c) => c.method === 'user' && c.orchardFallback),
      'Claude receives fallback list',
    );
    assert(
      calls.some((c) => c.method === 'thinking' && c.off),
      'Claude accepts an explicit zero',
    );
  }
  await visit('Settings');
  await reset('codex');
  await visit('Chats');
  await newChat();
  await select('codex');
  console.log(
    name,
    'passed instructions, provider dispatch, schema validation, output, recovery and overrides',
  );
}
