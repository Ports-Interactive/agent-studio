// Run inside --terminal-login so only the owner of a freshly staged
// profile can receive the ticket. No ticket or transcript enters the probe.
import { strict as assert } from 'node:assert';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';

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

export async function afterRestore(driver, choose, terminal) {
  const { input, profile, press, saved, send, shot, type, until } = driver;
  // A retained device import is private to Studio. The delegated account
  // receives a Codex rollout only if the owner allows this specific copy.
  assert.ok(existsSync(join(profile, '.studio-qa')));
  const id = randomUUID();
  const project = join(profile, 'projects', 'Revise');
  const fileName = 'rollout-2026-12-19T04-18-00-' + id + '.jsonl';
  const folder = process.argv.includes('--archived-transfer') ? 'archived_sessions' : 'sessions';
  const origin = join(folder, fileName);
  const relative = join('sessions', fileName);
  const fixture = join(profile, 'fixture-history', '.codex');
  const external = join(profile, 'terminal-test-home', '.codex');
  const shadow = join(profile, 'profiles', 'codex', terminal.id);
  const stamp = '2026-12-19T04:18:00.000Z';
  const data = [
    { type: 'session_meta', payload: { id, source: 'cli', cwd: project, timestamp: stamp } },
    { type: 'event_msg', payload: { type: 'user_message', message: 'Inspect the orchard' } },
  ]
    .map((line) => JSON.stringify(line) + '\n')
    .join('');
  mkdirSync(project, { recursive: true });
  mkdirSync(join(fixture, folder), { recursive: true });
  writeFileSync(join(fixture, origin), data, { flag: 'wx' });
  writeFileSync(
    join(fixture, 'session_index.jsonl'),
    JSON.stringify({ id, thread_name: 'Orchard notes' }) + '\n',
    { flag: 'wx' },
  );
  await choose('exit-connections');
  await until((s) => s.page === 'Chats' && !s.panel, 'Return from Connections');
  await press('composer-text');
  input('home');
  await type('/import ');
  await press('submit');
  const ready = (s) =>
    s.revision.dialog === 'import' && !s.revision.loading && !s.revision.busy && !s.revision.error;
  await until(
    (s) => ready(s) && !s.revision.device && s.revision.count === 0,
    'Keep terminal history outside ordinary import listings',
  );
  await press('revision-device');
  await until(
    (s) => ready(s) && s.revision.device && s.revision.count === 1,
    'Choose only the device fixture',
  );
  await press('revision-all');
  await until((s) => ready(s) && s.revision.selected === 1, 'One selected session');
  await press('revision-confirm');
  await until((s) => ready(s) && s.revision.saved === 1 && !s.saving, 'Save the private snapshot');
  await press('revision-open-0');
  await until((s) => !s.revision.dialog && s.messages === 4 && !s.saving, 'Open imported chat');
  const current = () => saved().chats.find((c) => c.title === 'Orchard notes');
  assert.ok(current());
  if (current().settings.connectionId !== terminal.id) {
    await press('location-2');
    await press('agent-' + terminal.id);
    await until(
      (s) => !s.saving && !s.panel && current().settings.connectionId === terminal.id,
      'Select the terminal account',
    );
  }
  await send('Which pear variety?');
  await until(
    (s) =>
      s.panel && s.running === 1 && s.controls['transfer-once'] && s.controls['transfer-saved'],
    'Authorize a new destination',
  );
  assert(!existsSync(join(external, relative)));
  assert(!existsSync(join(shadow, relative)));
  await shot('transfer-import');
  await press('transfer-once');
  await until(
    (s) => !s.saving && !s.running && !s.panel && s.messages === 6 && s.outcome === 'complete',
    'Fork imported session in the terminal account',
  );
  assert.equal(readFileSync(join(fixture, origin), 'utf8'), data);
  if (folder === 'archived_sessions') {
    assert(!existsSync(join(fixture, relative)));
    assert(!existsSync(join(external, origin)));
  }
  assert.equal(readFileSync(join(external, relative), 'utf8'), data);
  assert(!existsSync(join(shadow, relative)));
  const logs = readFileSync(join(external, 'fixture.jsonl'), 'utf8')
    .trim()
    .split('\n')
    .map((s) => JSON.parse(s));
  assert.equal(logs.findLast((entry) => entry.method === 'thread/fork').from, id);
  await press('connections');
  await until((s) => s.page === 'Connections' && !s.panel, 'Return from the imported thread');
  console.log('Windows private history import and destination-specific one-time approval passed.');
}
