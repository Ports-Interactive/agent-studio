// GPUI input on both targets. The app-server peer answers the real request
// types and deliberately refuses the first steer, leaving the rest active.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { preferences } from './preferences.mjs';

export async function persistent(driver) {
  const { page, name, input, until, press, profile, saved, shot, state, send } = driver;
  const { newChat, select } = preferences(driver);
  if ((await state()).messages) await newChat();
  const account = await select('codex');
  const start = '[persistent-wake] ' + name;
  const chat = () => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === start);
  const disk = async (predicate, label) => {
    const deadline = Date.now() + 35000;
    for (;;) {
      try {
        const current = chat();
        if (current && predicate(current.messages[1], current)) return current;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      assert(Date.now() < deadline, label);
      await pause(100);
    }
  };
  const open = async () => {
    if ((await state()).controls.expand) await press('expand');
    await until((s) => s.controls.effort && !s.panel, 'Open the composer');
  };
  const level = async (index, expected) => {
    await open();
    await press('effort');
    await until((s) => s.panel && s.controls['level-' + index], 'Select reasoning');
    await press('level-' + index);
    await until((s) => s.composition.level === expected, 'Choose ' + expected);
    if (page) await page.keyboard.press('Escape');
    else input('escape');
    await until((s) => !s.panel, 'Close reasoning');
  };
  await level(4, 'persistent');
  await send(start);
  const rested = (s) =>
    s.composition?.rest &&
    s.composition.direct &&
    !s.queue &&
    s.messages === 2 &&
    s.outcome === 'running' &&
    !s.saving;
  await until((s) => rested(s) && s.composition.upNext, 'Rest with a next action', 40000);
  assert(!(await state()).controls.steer);
  const first = (await disk((m) => m.resting?.upNext, 'Save first rest')).messages[1];
  assert.equal(first.settings.persistent, true);
  assert.equal(first.modelName, 'Fixture');
  assert.equal(first.resting.upNext, 'I will check the next report.');
  assert(first.resting.until > Date.now());
  await shot('persistent-sleep');
  const wake = 'Check the report now';
  await send(wake);
  await until(
    (s) =>
      rested(s) &&
      s.composition.upNext &&
      s.composition.issue &&
      !s.composition.steering &&
      s.draft === wake.length,
    'Rejected steer leaves the rest and draft intact',
    30000,
  );
  assert.equal(chat().messages[1].steering?.length ?? 0, 0);
  await shot('persistent-rejected');
  await open();
  const picture = fileURLToPath(new URL('../../static/icons/icon-192.png', import.meta.url));
  if (page) {
    const chooser = page.waitForEvent('filechooser');
    await press('attach-image');
    await (await chooser).setFiles(picture);
  } else await driver.attach();
  await until((s) => s.attachments === 1 && !s.uploads && s.composition.send, 'Add an image');
  await press('submit');
  await until(
    (s) =>
      rested(s) &&
      !s.composition.upNext &&
      !s.composition.steering &&
      !s.draft &&
      !s.attachments &&
      !s.composition.issue,
    'A changed steer reaches the same turn and starts a second rest',
    40000,
  );
  const second = (
    await disk(
      (m) =>
        m.steering?.length === 1 && m.resting?.until && m.resting.revision > first.resting.revision,
      'Save image and second rest',
    )
  ).messages[1];
  assert.equal(second.runId, first.runId);
  assert.equal(second.resting.upNext, undefined);
  assert.equal(second.steering[0].text, wake);
  const hash = createHash('sha256').update(readFileSync(picture)).digest('hex');
  assert.equal(second.images[0].hash, hash);
  assert.equal(second.images[0].data, undefined);
  assert.deepEqual(second.steeringPlaces[0].images, [second.images[0].id]);
  assert.deepEqual(readFileSync(join(profile, 'images', hash)), readFileSync(picture));
  await shot('persistent-image');
  const finish = 'Finish the report';
  await send(finish);
  await until(
    (s) =>
      s.messages === 2 &&
      s.outcome === 'complete' &&
      !s.running &&
      !s.draft &&
      !s.composition.rest &&
      !s.composition.steering &&
      !s.saving &&
      !s.queue,
    'Finish without a queued message or an extra turn',
    40000,
  );
  const last = (
    await disk((m) => m.status === 'complete' && m.steering?.length === 2, 'Save both steers')
  ).messages[1];
  assert.equal(last.runId, first.runId);
  assert.deepEqual(
    last.steering.map((v) => v.text),
    [wake, finish],
  );
  assert(last.steering[0].sequence < last.steering[1].sequence);
  assert(!last.resting?.until);
  const rests = last.blocks.map((b) => b.tool).filter((t) => t?.operation === 'rest');
  assert.equal(rests.length, 2);
  assert(rests.every((t) => t.status === 'complete'));
  assert.match(JSON.stringify(rests[0]), /Started the first report/);
  await shot('persistent-reply');
  await level(2, 'medium');
  await send('Regular reply');
  await until(
    (s) => s.messages === 4 && s.outcome === 'complete' && !s.saving,
    'Return to regular reasoning',
    30000,
  );
  const regular = await disk((m, c) => c.messages[3]?.status === 'complete', 'Save regular reply');
  assert.equal(regular.messages[3].settings.persistent, false);
  assert.equal(regular.messages[3].modelName, first.modelName);
  const events = readFileSync(join(profile, 'profiles', 'codex', account, 'fixture.jsonl'), 'utf8')
    .trim()
    .split('\n')
    .map((l) => JSON.parse(l));
  const [a, b] = events.filter((e) => e.method === 'turn/start').slice(-2);
  assert.equal(a.effort, 'persistent');
  assert.equal(b.effort, 'medium');
  assert.equal(a.threadId, b.threadId);
  const steers = events.filter((e) => e.method === 'turn/steer' && e.turnId === a.turnId);
  assert.deepEqual(
    steers.map((e) => [e.accepted, e.images]),
    [
      [false, 0],
      [true, 1],
      [true, 0],
    ],
  );
  console.log(name, 'passed two rests, rejection, image wake, steering and return to medium');
}
