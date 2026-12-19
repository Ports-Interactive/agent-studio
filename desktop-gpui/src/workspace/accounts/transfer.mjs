// Run inside --terminal-login so only the owner of a freshly staged
// profile can receive the ticket. No ticket or transcript enters the probe.
import { strict as assert } from 'node:assert';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export async function exercise(driver, source, first) {
  const { press, profile, saved, send, shot, until } = driver;
  const managed = first.connections.find((connection) =>
    first.accounts.some((a) => a.provider === 'codex' && a.id === connection.accountId),
  );
  assert.ok(managed && !managed.terminalLogin);
  assert.ok(source.terminalLogin);
  const real = join(profile, 'terminal-test-home', '.codex');
  const privatePath = join(profile, 'profiles', 'codex', managed.id);
  const shadow = join(profile, 'profiles', 'codex', source.id);
  assert.ok(existsSync(join(profile, '.studio-qa')));
  const records = (folder) =>
    readFileSync(join(folder, 'fixture.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  const thread = (folder) =>
    records(folder).findLast((row) => row.method === 'turn/start').threadId;
  const stage = (folder) => {
    const key = thread(folder);
    assert.match(key, /^[a-f0-9-]{36}$/);
    const file = join('sessions', 'rollout-2026-12-19-' + key + '.jsonl');
    const data = [
      { type: 'session_meta', payload: { id: key } },
      {
        type: 'response_item',
        payload: {
          type: 'message',
          role: 'assistant',
          content: [{ type: 'output_text', text: 'Codex answer' }],
        },
      },
    ]
      .map((line) => JSON.stringify(line) + '\n')
      .join('');
    mkdirSync(join(folder, 'sessions'), { recursive: true });
    writeFileSync(join(folder, file), data, { flag: 'wx' });
    return { key, file, data };
  };
  const current = () => saved().chats[0];
  const original = current();
  assert.equal(original.settings.connectionId, source.id);
  const switchTo = async (account) => {
    await press('location-2');
    await press('agent-' + account.id);
    await until(
      (s) => !s.panel && !s.saving && current().settings.connectionId === account.id,
      'Switch the active chat without a history prompt',
    );
  };
  const pending = async (note) => {
    await until(
      (s) =>
        s.panel &&
        s.running === 1 &&
        s.controls['transfer-once'] &&
        s.controls['transfer-saved'] &&
        s.controls['transfer-cancel'],
      note,
    );
  };
  const finished = async (count, phase = 'complete') => {
    await until(
      (s) => !s.panel && !s.running && !s.saving && s.messages === count && s.outcome === phase,
      'Resolve the selected transfer outcome',
    );
    assert.equal(current().id, original.id);
  };
  const from = stage(real);
  await switchTo(managed);
  await send('Review the original thread');
  await pending('Ask the local owner before reading terminal history');
  assert(!existsSync(join(privatePath, from.file)));
  await shot('transfer-authorize');
  await press('transfer-once');
  await finished(4);
  assert.equal(readFileSync(join(privatePath, from.file), 'utf8'), from.data);
  assert.equal(readFileSync(join(real, from.file), 'utf8'), from.data);
  assert(
    records(privatePath).some((entry) => entry.method === 'thread/fork' && entry.from === from.key),
  );
  await send('Stay on this account');
  await finished(6);
  const reverse = stage(privatePath);
  await switchTo(source);
  await send('Use my terminal again');
  await pending('Confirm a copy into a terminal account');
  assert(!existsSync(join(real, reverse.file)));
  await shot('transfer-reverse');
  await press('transfer-saved');
  await finished(8);
  assert(!existsSync(join(real, reverse.file)));
  assert(!existsSync(join(shadow, reverse.file)));
  assert.equal(readFileSync(join(privatePath, reverse.file), 'utf8'), reverse.data);
  assert.equal(
    records(real).findLast((entry) => entry.method === 'turn/start').receivedInitial,
    true,
  );
  const cancelled = stage(real);
  await switchTo(managed);
  await send('Carry on after I review access');
  await pending('Keep new replies independent');
  await press('transfer-cancel');
  await finished(10, 'cancelled');
  assert(!existsSync(join(privatePath, cancelled.file)));
  assert.equal(readFileSync(join(real, cancelled.file), 'utf8'), cancelled.data);
  console.log('Local one-time transfer, native resume, replay and cancellation passed.');
}

export async function afterRevocation(driver, choose) {
  const { press, saved, shot, until } = driver;
  const current = () => saved().chats[0];
  const chat = current();
  assert.equal(chat.messages.at(-1).status, 'cancelled');
  await choose('exit-connections');
  await until(
    (s) => s.page === 'Chats' && !s.panel && !s.saving && s.messages === 10,
    'Continue the selected chat after revoking its original login',
  );
  // Retry the stopped message. Appending a second human turn instead would
  // leave history that the native session never received.
  const tail = await until(
    (s) => s.controls['retry-reply'] || s.controls['jump-tail'],
    'Find the interrupted request',
  );
  if (!tail.controls['retry-reply']) await press('jump-tail');
  await press('retry-reply');
  await until(
    (s) =>
      s.panel &&
      s.running === 1 &&
      s.controls['transfer-saved'] &&
      !s.controls['transfer-once'] &&
      s.controls['transfer-cancel'],
    'A retired login cannot grant an automatic copy',
  );
  await shot('transfer-revoked');
  await press('transfer-saved');
  await until(
    (s) => !s.panel && !s.running && !s.saving && s.messages === 10 && s.outcome === 'complete',
    'Confirm the boundary between the saved and new session',
  );
  assert.equal(current().id, chat.id);
  assert.equal(current().settings.connectionId, chat.settings.connectionId);
  await press('connections');
  await until((s) => s.page === 'Connections' && !s.panel, 'Return to the owner’s connection');
}
