// Real private relay, synthetic host. A queued request and a running
// native process are different evidence from a copied "running" row.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../relay-client/tests/fixture.mjs';
import { phone } from './phone.mjs';

async function poll(read, label) {
  const end = Date.now() + 50000;
  do {
    try {
      const value = await read();
      if (value) return value;
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
    }
    await pause(120);
  } while (Date.now() < end);
  throw Error(label);
}

export async function detached({ relay, press, send, until, shot, saved }) {
  const { call } = testDevice(relay);
  const reads = (chat) => relay.counts.get('GET /v1/jobs/' + chat.messages[1].runId) ?? 0;
  const disk = (chat) => saved().chats.find((row) => row.id === chat.id)?.messages[1];
  await send('[hold] Keep this real process active');
  await until((s) => s.running === 1 && s.messages === 2 && !s.saving, 'Hold a local turn');
  const live = saved().chats[0];
  await poll(async () => (await call('v1/state/manifest')).chats[live.id], 'Publish running reply');
  const copy = (title) => {
    const user = {
      ...live.messages[0],
      id: randomUUID(),
      blocks: [{ type: 'markdown', text: title }],
    };
    const reply = {
      id: randomUUID(),
      role: 'assistant',
      createdAt: user.createdAt,
      runId: randomUUID(),
      settings: live.messages[1].settings,
      status: 'running',
      blocks: [{ type: 'markdown', text: 'A durable checkpoint.' }],
    };
    return { ...live, id: randomUUID(), title, titleStatus: 'fallback', messages: [user, reply] };
  };
  const stopped = copy('Detached reply to stop');
  const orphan = copy('Detached reply to recover');
  await poll(async () => {
    const { revision } = await call('v1/state/revision');
    try {
      await call('v1/state/patch', { revision, upsert: [stopped, orphan] });
      return true;
    } catch (error) {
      if (error.message.endsWith('(409)')) return false;
      throw error;
    }
  }, 'Publish the two detached replies');
  await poll(
    () => reads(orphan) && reads(stopped) && disk(stopped)?.status === 'running',
    'First independent absence checks',
  );
  const started = Date.now();
  assert.equal(disk(orphan)?.status, 'running');
  await press('open-' + stopped.id);
  await until(
    (s) => s.messages === 2 && s.outcome === 'running' && s.composition.stop,
    'Observe unowned turn',
  );
  await pause(680);
  await press('submit');
  await until((s) => s.outcome === 'cancelled' && !s.saving, 'Settle immediately on Stop', 12000);
  assert.equal(disk(stopped).error, 'This response is no longer running.');
  assert.equal(disk(orphan).status, 'running');
  assert.equal(disk(live).status, 'running');
  await shot('orphan-stop');
  await poll(() => disk(orphan)?.status === 'cancelled', 'Settle a running row with no job');
  assert(Date.now() - started >= 19500, 'Honor the 20s job publication grace period');
  assert(reads(orphan) >= 2 && reads(stopped) >= 2);
  assert.equal(reads(live), 0, 'Never poll a live local run as a missing remote job');
  assert.equal(disk(orphan).error, 'This response is no longer running.');
  assert.equal(disk(orphan).blocks[0].text, 'A durable checkpoint.');
  assert.equal(disk(live).status, 'running');
  // This fixture intentionally pages the response after the first chat.
  // Inspect every id even when the other row has already reached the relay.
  for (const row of [stopped, orphan]) {
    await poll(async () => {
      const { chats } = await call('v1/state/chats', { ids: [row.id] });
      return (
        chats.length === 1 &&
        chats[0].id === row.id &&
        chats[0].messages[1].status === 'cancelled' &&
        chats[0].messages[1].error === 'This response is no longer running.'
      );
    }, 'Publish ' + row.title);
  }
  await press('open-' + live.id);
  await until(
    (s) => s.outcome === 'running' && s.composition.stop && s.running === 1,
    'Return to independent live reply',
  );
  await pause(680);
  await press('submit');
  await until(
    (s) => !s.running && s.outcome === 'cancelled' && !s.saving,
    'User cancels the separate live reply',
  );
  assert.notEqual(disk(live).error, 'This response is no longer running.');
  await shot('orphan-recovered');
  console.log(
    'Windows passed immediate Stop, timed recovery, retained checkpoint, relay publication and independent live process',
  );
}

export async function observer({ relay, name, browser, desktop, press, type, until, shot }) {
  const { call } = testDevice(relay);
  const requests = relay.observeRuns();
  await type('[hold] Answer on ' + name);
  await press('submit');
  await until(
    (s) => s.running === 1 && !s.saving && requests.length === 1,
    'Run on the first phone',
    30000,
  );
  const [run] = requests;
  const target = () => desktop.saved().chats.find((c) => c.messages.some((m) => m.runId === run));
  await desktop.until((s) => s.running === 1 && !s.saving && target(), 'Accept run on host', 30000);
  const id = target().id;
  const attempts = () => relay.counts.get('POST /v1/jobs/' + run + '/cancel') ?? 0;
  const ctx = await browser.newContext(phone);
  try {
    const page = await ctx.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.name));
    await page.goto(relay.origin + '/?qa=1');
    const find = async (key) =>
      poll(
        async () => (await page.evaluate(() => window.studioFrame))?.controls[key],
        'Locate observer ' + key,
      );
    const tap = async (key) => {
      const [x, y, w, h] = await find(key);
      await page.touchscreen.tap(x + w / 2, y + h / 2);
    };
    await page.waitForFunction(
      () => window.studioFrame?.relay === 'Disconnected' && window.studioFrame?.controls?.pair,
    );
    const [x, y, w] = await find('pair');
    await page.touchscreen.tap(x + w / 2, y - 29);
    await page.keyboard.insertText(relay.key);
    await pause(160);
    await tap('pair');
    await page.waitForFunction(
      () => window.studioFrame?.ready && window.studioFrame?.controls['open-nav'],
    );
    await tap('open-nav');
    await tap('open-' + id);
    await page.waitForFunction(() => {
      const s = window.studioFrame;
      return !s.running && s.outcome === 'running' && s.composition.stop;
    });
    await pause(700);
    relay.fault = 'reject-cancel';
    await tap('submit');
    await poll(
      async () => (await page.evaluate(() => window.studioFrame)).warning,
      'Observer sees rejected Stop',
    );
    console.log(name, 'observer saw rejected Stop', attempts());
    assert.equal(attempts(), 1);
    assert.equal((await call('v1/jobs/' + run)).cancel, false);
    // Make the deliberate retry a separate tap after the Stop guard.
    await pause(700);
    relay.fault = 'lose-cancel';
    await tap('submit');
    await poll(() => attempts() >= 2, 'Observer retries Stop');
    await poll(
      async () => (await page.evaluate(() => window.studioFrame)).outcome === 'cancelled',
      'Observer sees terminal state',
    );
    await until(
      (s) => s.outcome === 'cancelled' && !s.running && !s.saving,
      'Observer stopped the original phone',
      40000,
    );
    await desktop.until(
      (s) => !s.running && !s.saving && target()?.messages.at(-1).status === 'cancelled',
      'Host confirmed cancellation',
      30000,
    );
    assert.equal(attempts(), 2);
    assert.equal((await call('v1/jobs/' + run)).status, 'cancelled');
    assert.deepEqual(requests, [run]);
    assert.deepEqual(errors, []);
    await shot('observer-stopped');
    console.log(
      name,
      'passed independent authenticated observer, rejected Stop and accepted Stop without replay',
    );
  } finally {
    await ctx.close();
  }
}
