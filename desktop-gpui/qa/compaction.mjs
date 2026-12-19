// Exercise the actual GPUI controls, v4 files, relay and IPC. The CLI is the
// disposable test process. A synthetic peer gives one reply an aged cache.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../relay-client/tests/fixture.mjs';
import { preferences } from './preferences.mjs';

async function poll(get, description) {
  const deadline = Date.now() + 30000;
  for (;;) {
    const value = await get();
    if (value) return value;
    assert(Date.now() < deadline, description);
    await pause(125);
  }
}

function controls(driver) {
  const { until, press } = driver;
  const form = preferences(driver);
  const size = (field, value) =>
    until(
      (s) =>
        !s.saving &&
        !s.compaction.busy &&
        !s.compaction.error &&
        s.compaction[field === 'chat' ? 'size' : field] === value,
      'Commit ' + field + ' compaction ' + value,
    );
  async function choose(field, choice) {
    const trigger = 'compact-' + field;
    const option = trigger + '-' + choice;
    await form.tap(trigger, field === 'chat');
    await until((s) => s.controls[option], 'Show ' + option);
    await press(option);
    if (choice === 'custom') {
      await until(
        (s) => s.compaction.custom === trigger && s.controls[trigger + '-size'],
        'Show custom size',
      );
    } else await size(field, choice === 'auto' ? null : choice);
  }
  async function open(manual) {
    await press('usage-strip');
    await until(
      (s) => s.panel && s.controls['compact-chat'] && s.compaction.manual === manual,
      'Compaction controls, manual ' + manual,
    );
  }
  return { ...form, choose, size, open };
}

// An independent, synthetic replica ages one real CLI turn. No local or
// global clock changes. Exercise expiration without pressing any controls.
async function promptCache(driver, chat, shot) {
  const { page, relay, until, name, saved } = driver;
  const peer = testDevice(relay);
  await poll(
    async () => (await peer.call('v1/state/manifest')).chats[chat.id],
    'Publish the Claude fixture',
  );
  const replica = saved().chats.find((saved) => saved.id === chat.id);
  assert.equal(replica.messages.length, 2);
  const reply = replica.messages[1];
  assert.equal(reply.settings.provider, 'claude');
  assert.equal(reply.status, 'complete');
  const expires = Date.now() + 12_000;
  reply.usage.cache = { at: new Date(expires - 300_000).toISOString(), ttl: 300 };
  reply.usage.revision++;
  const { revision } = await peer.call('v1/state/revision');
  const response = await peer.call('v1/state/patch', { revision, upsert: [replica] });
  assert(!response.conflict);
  const current = await until(
    (s) =>
      s.compaction.cache === expires &&
      s.controls['prompt-cache'] &&
      s.compaction.cacheLabel?.startsWith('Prompt cache until '),
    'Clock from the latest Claude request',
  );
  const text = current.compaction.cacheLabel;
  const clock = new Date(expires);
  const [, hours, minutes, suffix] = text.match(/(\d{1,2}):(\d{2})\s*([ap]m)?/i) ?? [];
  const hour = suffix ? (Number(hours) % 12) + (/pm/i.test(suffix) ? 12 : 0) : Number(hours);
  assert.equal(hour, clock.getHours(), text);
  assert.equal(Number(minutes), clock.getMinutes(), text);
  await controls(driver).show('prompt-cache', true);
  if (page) {
    const node = page.getByText(text, { exact: true }).first();
    await node.waitFor();
    assert.equal(
      await node.getAttribute('aria-description'),
      'Kept 5 minutes from the latest request',
    );
  }
  await shot('cache-active');
  await until(
    (s) =>
      s.panel &&
      s.compaction.cache === expires &&
      s.compaction.cacheLabel === 'Prompt cache expired',
    'Refresh the visible clock without editor input',
  );
  assert(Date.now() >= expires);
  if (page) await page.getByText('Prompt cache expired', { exact: true }).first().waitFor();
  await shot('cache-expired');
  console.log(name, 'passed live Claude prompt cache clock and automatic expiry');
}

export async function compaction(driver) {
  const { until, press, shot, send, state, typeDraft, saved, profile, page, name } = driver;
  const { visit, select, newChat, change, tap, choose, size, open } = controls(driver);
  const snapshot = (stage) => shot((page ? '' : 'desktop-') + 'compact-' + stage);
  const records = (provider, id) =>
    readFileSync(join(profile, 'profiles', provider, id, 'fixture.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  const defaults = (expected) =>
    poll(() => {
      const data = saved().meta.autoCompactDefaults;
      return (
        data &&
        Object.keys(data).length === Object.keys(expected).length &&
        Object.keys(expected).every((k) => data[k] === expected[k])
      );
    }, 'Host commits shared sizes');

  if ((await state()).messages) await newChat();
  const codex = await select('codex');
  await visit('Settings');
  const initial = await until(
    (s) => s.controls['compact-claude'] && s.controls['compact-codex'],
    'Default controls',
  );
  assert.equal(!!initial.controls['compact-idle'], !page);
  await choose('claude', 200000);
  await choose('codex', 'custom');
  await change('compact-codex-size', '0');
  await until((s) => !s.compaction.valid, 'Refuse zero');
  await tap('compact-codex-apply');
  await until(
    (s) => s.compaction.custom === 'compact-codex' && !s.compaction.codex,
    'Stay open on invalid size',
  );
  await change('compact-codex-size', '120000.5');
  await until((s) => !s.compaction.valid, 'Refuse a fractional threshold');
  await change('compact-codex-size', '376543');
  await until((s) => s.compaction.valid, 'Valid custom size');
  await snapshot('custom');
  await tap('compact-codex-apply');
  await size('codex', 376543);
  await defaults({ claude: 200000, codex: 376543 });
  await snapshot('defaults');
  await visit('Chats');
  await size('chat', 376543);
  await open(false);
  await tap('compact-now', true);
  assert((await state()).panel, 'No reply to compact');
  await press('close-panel');
  await until((s) => !s.panel, 'Close empty usage');
  async function prompt(provider, initialSize, override) {
    const text = 'Compact ' + provider + ' from ' + name;
    const find = () => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === text);
    await send(text);
    await until(
      (s) => !s.saving && s.outcome === 'complete' && s.messages === 2,
      'Answer ' + provider,
    );
    const first = await poll(
      () => find()?.messages[1]?.status === 'complete' && find(),
      'Persist ' + text,
    );
    assert.equal(first.messages[1].settings.autoCompactTokens, initialSize);
    const draft = 'Unsent ' + provider;
    await typeDraft(draft);
    await open(true);
    if (provider === 'claude') await promptCache(driver, first, snapshot);
    await choose('chat', override);
    await snapshot(provider);
    await tap('compact-now', true);
    await until(
      (s) => !s.panel && s.outcome === 'complete' && !s.saving && s.messages === 4,
      'Compact ' + provider,
    );
    assert.equal((await state()).draft, draft.length, 'The unsent draft is independent');
    const chat = await poll(
      () => find()?.messages[3]?.status === 'complete' && find(),
      'Persist compaction',
    );
    assert.equal(chat.messages[2].blocks[0].text, '/compact');
    assert(!chat.messages[2].idleCompact);
    assert.equal(chat.messages[3].compact, true);
    assert.equal(chat.messages[3].settings.autoCompactTokens, override);
    assert.equal(chat.messages[1].settings.autoCompactTokens, initialSize);
    assert(chat.messages[3].compactions?.length, 'Real event reducer recorded a compaction');
    await snapshot(provider + '-done');
  }
  await prompt('codex', 376543, 500000);
  if (profile) {
    const turns = records('codex', codex);
    assert(turns.some((v) => v.method === 'thread/start' && v.compactTokens === 376543));
    assert(turns.some((v) => v.method === 'thread/compact/start'));
  }
  await newChat();
  const claude = await select('claude');
  await size('chat', 200000);
  await prompt('claude', 200000, 100000);
  if (profile) {
    const turns = records('claude', claude);
    assert(turns.some((v) => v.method === 'user' && v.compactTokens === 200000));
    assert(turns.some((v) => v.method === 'user' && v.compact && v.compactTokens === 100000));
  }
  await visit('Settings');
  await choose('codex', 'auto');
  await choose('claude', 'auto');
  await defaults({});
  await visit('Chats');
  await size('chat', 100000);
  await newChat();
  await select('gemini');
  await press('usage-strip');
  const unsupported = await until(
    (s) => s.panel && s.controls['refresh-usage'],
    'Gemini usage panel',
  );
  assert(!unsupported.controls['compact-chat'] && !unsupported.controls['compact-now']);
  await press('close-panel');
  await until((s) => !s.panel, 'Leave Gemini usage');
  await select('codex');
  await size('chat', null);
  console.log(
    name,
    'passed custom size, CLI settings, manual compaction, draft retention and scope',
  );
}

export async function idleCompaction(driver) {
  const { press, until, saved, shot, relay, send, raw, profile } = driver;
  const { visit, select, choose, open } = controls(driver);
  const peer = testDevice(relay);
  const conn = await select('claude');
  const prompt = 'Record an idle Claude conversation';
  const get = () => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
  await send(prompt);
  await until(
    (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving,
    'Save the live reply',
  );
  const original = get();
  await poll(async () => {
    const published = await peer.call('v1/state/manifest');
    return published.chats[original.id];
  }, 'Wait for first publication');

  // The real CLI reports wall time. Age the cache on an independent test replica
  // before opting into the schedule. Do not change the computer clock or user data.
  const chat = get();
  const reply = chat.messages[1];
  assert.deepEqual(reply.settings, chat.settings);
  const at = Date.now() - 54 * 60 * 1000 - 1000;
  reply.usage.cache = { at: new Date(at).toISOString(), ttl: 3600 };
  reply.usage.contextInput = 200000;
  reply.usage.revision++;
  const { revision } = await peer.call('v1/state/revision');
  const receipt = await peer.call('v1/state/patch', { revision, upsert: [chat] });
  assert(!receipt.conflict);
  await until(
    (s) => s.compaction.cache === at + 3600000 && !s.saving,
    'Receive the aged cache clock',
  );
  assert.equal(get().messages.length, 2);
  await press('composer-text');
  const pending = 'My next question';
  await raw(pending);
  await until((s) => s.draft === pending.length, 'Keep unsent draft');
  await visit('Settings');
  await choose('idle', 200000);
  assert.equal(saved().meta.preferences.idleCompactTokens, 200000);
  await shot('idle-threshold');
  await visit('Chats');
  await open(true);
  await shot('idle-clock');
  await press('close-panel');
  await until((s) => !s.panel && s.compaction.idle === 200000, 'Wait with the same chat open');
  const state = await until(
    (s) => s.messages === 4 && s.outcome === 'complete' && !s.saving,
    'Idle compaction before cache expiration',
    45000,
  );
  const result = get();
  assert.equal(result.updatedAt, chat.updatedAt);
  assert.equal(state.draft, pending.length);
  assert.equal(state.compaction.cache, null);
  assert.equal(result.messages[2].blocks[0].text, '/compact');
  assert.equal(result.messages[2].idleCompact, true);
  assert.equal(result.messages[3].idleCompact, true);
  assert(
    result.messages[3].compact &&
      result.messages[3].compactions.some((c) => c.status === 'complete'),
  );
  const log = readFileSync(join(profile, 'profiles', 'claude', conn, 'fixture.jsonl'), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));
  assert.equal(log.filter((v) => v.compact).length, 1);
  const { meta } = await peer.call('v1/state/meta');
  assert(!JSON.stringify(meta).includes('idleCompactTokens'));
  await shot('idle-result');
  await visit('Settings');
  await choose('idle', 'auto');
  assert(!('idleCompactTokens' in saved().meta.preferences));
  console.log('Windows passed opt-in idle compaction with the real relay, synthetic cache and CLI');
}
