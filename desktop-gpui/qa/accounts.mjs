import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { scroller } from './scroll.mjs';

function connections(saved) {
  const { fleet } = saved().meta;
  const ids = fleet.connections.filter((c) =>
    fleet.accounts.some((a) => a.id === c.accountId && a.provider === 'codex'),
  );
  const claude = fleet.connections.find((c) =>
    fleet.accounts.some((a) => a.id === c.accountId && a.provider === 'claude'),
  );
  const first = ids.find(
    (c) => c.accountId === fleet.accounts.find((a) => a.name === 'Codex QA')?.id,
  );
  assert(first && ids.length === 2 && claude, 'Fresh fixture connections');
  return { first, second: ids.find((c) => c !== first), claude };
}

export function list({ state, page, input, press, until }) {
  const scroll = scroller({ state, page, input }, 'connections-scroll');
  return async (key) => {
    const start = Date.now();
    for (;;) {
      const located = (s) => s.controls[key] && !s.inventory.checking;
      const { controls } = await until(located, 'Locate ' + key);
      const [, y, , h] = controls[key];
      const [, top, , height] = controls['connections-scroll'];
      assert(Date.now() - start < 10000, 'Could not scroll to ' + key);
      if (y >= top && y + h < top + height) {
        // Resolved identities can combine the two usage estimates above an
        // account and move the next account into the same hit region.
        await pause(180);
        const stable = await until(located, 'Settle ' + key);
        if (controls[key].every((n, i) => n === stable.controls[key][i])) return press(key);
        continue;
      }
      await scroll(y + h / 2 - top - height / 2);
    }
  };
}

export async function switchAccount(driver) {
  const { send, saved, press, until, type, shot } = driver;
  const { first, second } = connections(saved);
  await send('[hold] switch account');
  await until((s) => s.running === 1 && !s.saving, 'Start with the primary identity');
  const original = saved().chats[0];
  assert.equal(original.settings.connectionId, first.id);
  await press('connections');
  await list(driver)('manage-' + first.id);
  await press('disconnect-' + first.id);
  await press('remove-connection');
  await until((s) => s.accounts.error && s.accounts.count === 4, 'Block disconnect during turn');
  await shot('busy-account');
  await press('close-panel');
  await list(driver)('exit-connections');
  await until((s) => s.page === 'Chats' && s.running === 1, 'Resume running chat');
  await press('location-2');
  await press('agent-' + second.id);
  await until(
    (s) =>
      !s.panel && !s.saving && s.running && saved().chats[0].settings.connectionId === second.id,
    'Apply the other account to the next reply',
  );
  await press('composer-text');
  await type('Go on');
  await press('steer');
  await until(
    (s) => !s.running && !s.draft && s.outcome === 'complete' && !s.saving,
    'Steer original connection',
  );
  // A missing native record cannot be replaced by display history. Restore
  // a synthetic rollout, then require the next request to transfer it intact.
  await send('Without native history');
  await until(
    (s) => s.messages === 4 && s.outcome === 'error' && !s.saving,
    'Require native transcript',
  );
  assert.match(saved().chats[0].messages[3].error, /native transcript.*unavailable/i);
  await shot('missing-transcript');
  const dir = (id) => join(driver.profile, 'profiles', 'codex', id);
  const records = (id) =>
    readFileSync(join(dir(id), 'fixture.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  const thread = records(first.id).find((r) => r.method === 'thread/start').threadId;
  assert.match(thread, /^[\da-f-]{36}$/i);
  const when = original.createdAt;
  const data = [
    { type: 'session_meta', payload: { id: thread, timestamp: when } },
    {
      type: 'response_item',
      payload: {
        type: 'message',
        role: 'user',
        content: [{ type: 'input_text', text: '[hold] switch account' }],
      },
    },
    {
      type: 'response_item',
      payload: {
        type: 'message',
        role: 'assistant',
        content: [{ type: 'output_text', text: 'First account' }],
      },
    },
  ]
    .map((r) => JSON.stringify({ ...r, timestamp: when }) + '\n')
    .join('');
  const relative = join('sessions', 'rollout-2026-12-18-' + thread + '.jsonl');
  mkdirSync(join(dir(first.id), 'sessions'), { recursive: true });
  writeFileSync(join(dir(first.id), relative), data, { flag: 'wx' });
  await press('retry-reply');
  await until(
    (s) => s.messages === 4 && s.outcome === 'complete' && !s.saving,
    'Use new connection',
  );
  assert.equal(readFileSync(join(dir(second.id), relative), 'utf8'), data);
  assert(records(second.id).some((r) => r.method === 'thread/fork' && r.from === thread));
  const chat = saved().chats.find((c) => c.id === original.id);
  assert.equal(chat.messages[1].settings.connectionId, first.id);
  assert.equal(chat.messages[1].runId, original.messages[1].runId);
  assert.equal(chat.messages[1].steering.length, 1);
  assert.equal(chat.messages[3].settings.connectionId, second.id);
  assert.equal(chat.messages[3].status, 'complete');
  assert.notEqual(chat.messages[3].runId, chat.messages[1].runId);
  await shot('switched-account');
}

// A saved Codex conversation remains independent of the account picked for
// the next conversation. The Viewer cannot change the desktop's defaults.
async function rememberStarts(driver, choose, claude, second) {
  const { page, press, until, type, saved, name = 'native' } = driver;
  const source = saved().chats.find((c) => c.settings.connectionId === second.id);
  assert(source || process.argv.includes('--web-only'));
  const original = saved().meta.preferences;
  const picked = (s, provider, id) =>
    s.page === 'Chats' &&
    !s.drawer &&
    !s.panel &&
    !s.saving &&
    s.provider === provider &&
    s.balance.selected === id &&
    !s.balance.following &&
    !s.running &&
    s.auth === 'ready' &&
    s.models > 0;
  const scratch = (s, provider, id) =>
    picked(s, provider, id) && s.composition.scratch && !s.messages && !s.draft;
  const reopen = async () => {
    if (page) await press('open-nav');
    await press('open-' + source.id);
    await until(
      (s) => picked(s, 'codex', second.id) && s.messages === source.messages.length,
      'Open an existing conversation on the other provider',
    );
  };
  const next = async (provider, id) => {
    if (source) await reopen();
    await press(page ? 'mobile-new' : 'nav-add');
    const selected = await until(
      (s) => s.page === 'Chats' && !s.drawer && s.composition.scratch && !s.saving && s.models > 0,
      'Start a new conversation after ' + provider,
    );
    assert.equal(selected.provider, provider, 'New conversation forgot its chosen provider');
    assert.equal(selected.balance.selected, id, 'New conversation forgot its chosen account');
    const prefs = saved().meta.preferences;
    assert.equal(prefs.lastProvider, page ? original.lastProvider : provider);
    assert.deepEqual(
      prefs.connectionByProvider[provider],
      page ? original.connectionByProvider[provider] : id,
    );
  };
  await choose('chat-' + claude.id);
  await until(
    (s) => scratch(s, 'claude', claude.id),
    'Chat from Connections pins the named Claude account',
  );
  await next('claude', claude.id);
  if (source) {
    await reopen();
    if ((await driver.state()).controls.expand) await press('expand');
    await press('composer-text');
    await type('/new ');
    await until((s) => s.draft === 5 && s.composition.send, 'Issue /new in saved Codex chat');
    await press('submit');
    await until((s) => scratch(s, 'codex', second.id), 'Start with the agent from /new');
    await next('codex', second.id);
    assert.deepEqual(saved().chats.find((c) => c.id === source.id).settings, source.settings);
  }
  console.log(name, 'explicit Chat and /new keep agent defaults on this device');
}

export async function exerciseAccounts(driver) {
  const { page, press, until, shot, type, saved, name = 'native' } = driver;
  const { second, first, claude } = connections(saved);
  const choose = list(driver);
  if (page) await press('open-nav');
  await press('connections');
  await until((s) => s.page === 'Connections' && s.accounts.count === 4, 'Show Connections');
  await choose('manage-' + second.id);
  await until((s) => s.controls['account-name'], 'Edit identity');
  await type(' ' + name);
  const color = { native: 'pink', chromium: 'green', webkit: 'orange' }[name];
  await press('color-' + color);
  await until((s) => s.accounts.color === color, 'Select account color');
  await shot('account');
  await press('save-panel');
  await until(
    (s) => !s.panel && !s.accounts.saving && s.accounts.colors === 4,
    'Save name and color',
  );
  const deadline = Date.now() + 20000;
  for (;;) {
    const { fleet, accountColors } = saved().meta;
    if (
      fleet.accounts.find((a) => a.id === second.accountId)?.name.includes(name) &&
      accountColors?.find((a) => a.accountId === second.accountId)?.color === color
    )
      break;
    assert(Date.now() < deadline, 'Saved name and color did not reach desktop');
    await pause(120);
  }
  await shot('account-list');
  await choose('sign-in-' + (page ? claude.id : first.id));
  await until(
    (s) => s.login.phase === 'waiting' && s.controls['open-auth'],
    'Wait for CLI sign-in',
  );
  await press('open-auth');
  await until((s) => s.login.opened, 'Intercept browser launch');
  await shot('signin');
  if (page) {
    await until((s) => s.login.code && s.login.pending === 1, 'Remote Claude code request');
    for (const code of ['test#other', 'test#test-state']) {
      await press('login-code');
      await type(code);
      await press('signin-code');
      if (code.endsWith('other')) {
        await until((s) => s.login.error && s.login.pending === 1, 'Reject other session code');
        await shot('wrong-code');
      }
    }
    await until((s) => !s.panel && !s.login.pending && s.available === 4, 'Finish remote sign-in');
  } else {
    await press('cancel-login');
    await until((s) => !s.panel && !s.login.pending, 'Cancel sign-in');
  }
  await rememberStarts(driver, choose, claude, second);
  if (page) await press('open-nav');
  await press('connections');
  await choose('exit-connections');
  await until((s) => s.page === 'Chats', 'Close Connections');
  console.log(name, 'account, color and synthetic provider sign-in passed');
}

export async function unlinkAccount(driver) {
  const { press, until, shot, saved, profile } = driver;
  const { second } = connections(saved);
  const dir = join(profile, 'profiles', 'codex', second.id);
  assert.equal(realpathSync(dir), dir);
  const marker = join(dir, 'qa-profile-preservation.txt');
  writeFileSync(marker, 'synthetic login marker', { flag: 'wx' });
  const before = saved().chats.find((c) => c.settings.connectionId === second.id);
  assert(before);
  const choose = list(driver);
  await press('connections');
  await choose('manage-' + second.id);
  await press('disconnect-' + second.id);
  await press('keep-connection');
  await press('disconnect-' + second.id);
  await shot('disconnect');
  await press('remove-connection');
  await until((s) => !s.panel && !s.accounts.saving && s.accounts.count === 3, 'Remove connection');
  let { meta, chats } = saved();
  assert(meta.fleet.accounts.find((a) => a.id === second.accountId));
  assert(!meta.fleet.connections.find((c) => c.id === second.id));
  assert.deepEqual(
    chats.find((c) => c.id === before.id),
    before,
  );
  assert.equal(readFileSync(marker, 'utf8'), 'synthetic login marker');
  await choose('add-Codex');
  await press('link-' + second.accountId);
  await until((s) => s.accounts.linking, 'Link existing name');
  await shot('link');
  await press('add-account');
  await until(
    (s) => s.accounts.count === 4 && s.login.phase === 'waiting',
    'Sign in with new profile',
  );
  await press('cancel-login');
  await until((s) => !s.panel, 'Cancel linked account sign-in');
  const linked = saved().meta.fleet.connections.find((c) => c.accountId === second.accountId);
  assert(linked && linked.id !== second.id && linked.profile === 'isolated');
  assert.equal(saved().chats.find((c) => c.id === before.id).settings.connectionId, second.id);
  assert.equal(readFileSync(marker, 'utf8'), 'synthetic login marker');
  console.log('Disconnected and relinked, preserving old login directory and chat identity');
}
