// A Claude terminal login is not a history grant. Let the synthetic CLI
// refuse the matching ID, then use only the app's own saved messages.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export async function exercise(driver, choose) {
  const { press, shot, profile, start, shutdown, saved, send, until, type, state } = driver;
  assert.ok(existsSync(join(profile, '.studio-qa')));
  const home = join(profile, 'terminal-test-home');
  const ready = (s) => !s.panel && !s.saving && !s.accounts.saving;
  await choose('add-Claude');
  await until(
    (s) => s.panel && s.controls['account-name'] && s.controls['use-terminal-login'],
    'New Claude login',
  );
  await type('Claude fixture');
  await press('use-terminal-login');
  await until((s) => s.controls['allow-terminal-tools'], 'Select the existing login');
  await press('add-account');
  await until(
    (s) => ready(s) && s.accounts.count === 5 && s.available === 5,
    'Add the synthetic personal account',
  );
  const row = saved().meta.fleet.connections.find((c) => c.terminalLogin);
  assert.ok(row);
  await choose('chat-' + row.id);
  await until((s) => s.page === 'Chats' && !s.panel, 'New chat using the Claude terminal');
  await send('CLI TEST MESSAGE 1');
  const finished = async (count, phase) =>
    await until(
      (s) => !s.panel && !s.running && !s.saving && s.outcome === phase && s.messages === count,
      'Finish with ' + phase,
    );
  await finished(2, 'complete');
  const selected = saved().chats.find((c) => c.settings.connectionId === row.id);
  assert.ok(selected);
  const chat = () => saved().chats.find((c) => c.id === selected.id);
  const binding = () =>
    readFileSync(join(profile, 'native-sessions', selected.id + '.json'), 'utf8');
  const before = binding();
  const native = JSON.parse(before).id;
  assert.match(native, /^[0-9a-f-]{36}$/);
  const marker = join(home, '.fixture-no-resume');
  const missing = (type) => writeFileSync(marker, native + ' ' + type, { flag: 'wx' });
  const records = (method) =>
    readFileSync(join(home, '.claude', 'fixture.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line))
      .filter((entry) => entry.method === method);
  // The GUI can request a background title for this new conversation.
  // Count only actual messages from the authenticated human sender.
  const users = () => records('user').filter((entry) => entry.human);
  assert.equal(users().length, 1);
  await shutdown();
  await start();
  if (!state().controls['open-' + selected.id] && state().controls.History) await press('History');
  await press('open-' + selected.id);
  await until(
    (s) => s.messages === 2 && !s.saving,
    'Reopen the selected chat without a parked process',
  );
  const retry = async () => {
    const tail = await until(
      (s) => s.controls['retry-reply'] || s.controls['jump-tail'],
      'Find retry',
    );
    if (!tail.controls['retry-reply']) await press('jump-tail');
    await press('retry-reply');
  };
  const offer = async () => {
    await finished(4, 'error');
    assert(!existsSync(marker));
    assert.equal(binding(), before);
    assert.equal(users().length, 1);
    await retry();
    await until(
      (s) =>
        s.panel &&
        s.running === 1 &&
        s.controls['transfer-saved'] &&
        s.controls['transfer-cancel'] &&
        !s.controls['transfer-once'],
      'Explicitly request a fresh Claude session',
    );
    assert.equal(binding(), before);
    assert.equal(users().length, 1);
  };
  missing('stderr');
  await send('CLI TEST MESSAGE 2');
  await offer();
  await shot('terminal-resume');
  await press('transfer-cancel');
  await finished(4, 'cancelled');
  assert.equal(binding(), before);
  missing('result');
  await retry();
  await offer();
  await press('transfer-saved');
  await finished(4, 'complete');
  assert.equal(chat().settings.connectionId, row.id);
  assert.equal(users().length, 2);
  const latest = users().at(-1);
  assert(!latest.resumed && !latest.receivedInitial);
  const context = records('context').findLast((frame) => frame.session === latest.session);
  assert.equal(context.session, latest.session);
  assert(context.receivedInitial && !context.receivedFollowup);
  assert.notEqual(latest.session, native);
  assert.equal(latest.session, JSON.parse(binding()).id);
  await press('connections');
  await choose('manage-' + row.id);
  await press('disconnect-' + row.id);
  await press('remove-connection');
  await until(
    (s) => ready(s) && s.available === 4 && s.accounts.count === 4,
    'Remove the disposable Claude login',
  );
  console.log(
    'Windows Claude terminal refusal, explicit retry, cancellation and saved-message recovery passed',
  );
}
