import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

const schema =
  '{ "type": "object", "properties":{"answer":{"type":"string"},"count":{"type":"integer"}},"required":["answer","count"],"additionalProperties":false }';
const output = { answer: '[a](https://example.invalid) <!-- files:test -->', count: 3 };

// The same controls on Windows and each paired viewer. No mutation of the
// workspace, shortcuts around the transport, or direct calls into GPUI.
export async function instructions(driver) {
  const { press, until, state, saved, shot, send, page, name, profile } = driver;
  const shared = 'Shared orchard guidance for ' + name;
  const local = 'Orchard rules for ' + name;
  const records = (provider, id) => {
    const path = join(profile, 'profiles', provider, id, 'fixture.jsonl');
    if (!existsSync(path)) return [];
    return readFileSync(path, 'utf8')
      .trim().split('\n').filter(Boolean)
      .map((line) => JSON.parse(line));
  };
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
  const { visit, tap, change, select, newChat } = preferences(driver);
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
  const from = records('codex', codex).length;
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
    const title = await poll(
      () => find(prompt)?.titleStatus === 'generated' && find(prompt),
      'Name the chat without its guidance',
    );
    assert.equal(title.title, 'Orchard notes');
    const current = () => records('codex', codex).slice(from);
    const readUsage = () => current().filter((c) => c.method === 'account/rateLimits/read');
    await until((s) => s.controls['usage-strip'] && !s.usage.checking, 'Account usage');
    await press('usage-strip');
    await until((s) => s.panel && s.controls['refresh-usage'] && !s.usage.checking, 'Usage panel');
    const count = readUsage().length;
    await press('refresh-usage');
    await poll(() => readUsage().length > count, 'A new usage request reached the selected CLI');
    await until((s) => !s.usage.checking && !s.usage.error && s.usage.available, 'Usage response');
    await press('close-panel');
    await until((s) => !s.panel, 'Back from usage');
    const calls = current();
    assert.equal(calls.filter((c) => c.method === 'title').length, 1);
    for (const c of calls.filter((c) => ['title', 'account/rateLimits/read'].includes(c.method))) {
      assert.equal(c.guidance, false, c.method + ' must not receive guidance');
      assert.equal(c.schema, false, c.method + ' must not receive structured output settings');
    }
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
  const claudeFrom = records('claude', claude).length;
  const chat = await turn('Claude orchard ' + name);
  assert.equal(chat.messages[1].settings.fallbackModel, 'sonnet,haiku');
  assert.equal(chat.messages[1].settings.maxThinkingTokens, 0);
  assert(!chat.settings.outputSchema);
  if (profile) {
    const calls = records('claude', claude).slice(claudeFrom);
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
