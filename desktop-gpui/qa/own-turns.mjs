// Exercise actual parking, adoption and feed replay with a stream-json test
// process. Its unsolicited events are sent only when the UI has caught up.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function ownTurns(driver) {
  const { name, saved, profile, press, type, input, state, shot, until, page } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  const account = await select('claude');
  const marker = '[parked-mail] ' + name;
  const path = join(profile, 'profiles', 'claude', account, 'fixture.jsonl');
  const records = () =>
    readFileSync(path, 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  const disk = async (predicate, label) => {
    const expires = Date.now() + 45000;
    for (;;) {
      try {
        const chat = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === marker);
        if (chat && predicate(chat.messages)) return chat;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      assert(Date.now() < expires, label);
      await pause(100);
    }
  };
  const text = (m) => m.blocks.map((b) => b.text).join(' ');
  await type(marker);
  await press('submit');
  await until(
    (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving && !s.running,
    'Park the original process',
    30000,
  );
  const chat = await disk((rows) => rows[1]?.status === 'complete', 'Save original');
  const initial = chat.messages[1];
  assert.match(text(initial), /Waiting for the other session/);
  const armed = records()
    .filter((e) => e.method === 'armed')
    .at(-1);
  assert.match(armed.mailbox, /^[\da-f-]+$/i);
  const release = (phase) =>
    writeFileSync(join(profile, 'tmp', armed.mailbox + '-' + phase), '', { flag: 'wx' });
  const open = async () => {
    if (page) await press('open-nav');
    await press('open-' + chat.id);
  };
  const active = (count) =>
    until(
      (s) => s.messages === count && s.outcome === 'running' && !s.saving,
      'Follow a turn with ' + count + ' messages',
      40000,
    );
  await newChat();
  const draft = 'Keep this draft ' + name;
  await type(draft);
  await until((s) => !s.messages && s.draft === draft.length && !s.saving, 'Leave the parked chat');
  release('peer');
  const peer = await disk(
    (rows) => rows[3]?.status === 'running' && text(rows[3]).includes('Reading the note'),
    'Save unsolicited peer turn while another chat is open',
  );
  assert.equal(peer.messages[2].fromChat.name, 'Parcel desk');
  assert.equal(text(peer.messages[2]), 'The parcel arrived.');
  assert.equal((await state()).draft, draft.length);
  assert.equal((await state()).messages, 0);
  await shot('peer-hidden');
  await open();
  await active(4);
  await shot('peer-active');
  if (page) {
    await page.reload();
    await until((s) => s.ready && s.available === 4, 'Restore the Viewer', 45000);
    if ((await state()).messages !== 4) await open();
  } else {
    const reloads = (await state()).window.reloads;
    input('reload');
    await until((s) => s.window.reloads > reloads && s.running === 1, 'Recover peer reply');
  }
  await active(4);
  release('answer');
  await until(
    (s) => s.messages === 4 && s.outcome === 'complete' && !s.saving && !s.running,
    'Complete adopted peer turn after reload',
    40000,
  );
  await disk((rows) => rows[3]?.status === 'complete', 'Save peer result');
  release('report');
  await disk(
    (rows) => rows[5]?.status === 'running' && text(rows[5]).includes('The new timetable'),
    'Save unsolicited background report',
  );
  await active(6);
  await shot('report-active');
  release('finish');
  await until(
    (s) => s.messages === 6 && s.outcome === 'complete' && !s.saving && !s.running,
    'Complete the background report',
    40000,
  );
  const { messages } = await disk((rows) => rows[5]?.status === 'complete', 'Save report');
  const session = records().filter((e) => e.session === armed.session);
  const events = session.filter((e) => ['peer', 'report'].includes(e.method));
  assert.deepEqual(
    events.map((e) => e.method),
    ['peer', 'report'],
  );
  assert.equal(session.filter((e) => e.method === 'user').length, 1);
  assert.equal(messages.length, 6);
  assert.equal(new Set(messages.map((m) => m.id)).size, 6);
  assert.equal(messages[1].id, initial.id);
  assert.equal(messages[3].id, peer.messages[3].id);
  assert.match(text(messages[3]), /The parcel is here/);
  assert.equal(messages[4].fromWork.kind, 'work');
  assert.match(text(messages[4]), /Background work reported/);
  assert.match(text(messages[5]), /The next train leaves tonight/);
  for (const [i, event] of events.entries()) {
    assert.equal(event.pid, armed.pid);
    const reply = messages[3 + i * 2];
    assert.equal(reply.runId, event.id);
    assert.equal(reply.status, 'complete');
    assert.equal(reply.modelName, initial.modelName);
    assert.equal(reply.executionLabel, initial.executionLabel);
    assert.equal(reply.settings.connectionId, account);
  }
  await shot('report-complete');
  console.log(
    name,
    'passed unprompted peer, hidden draft, reload during reply and later work on one process',
  );
}
