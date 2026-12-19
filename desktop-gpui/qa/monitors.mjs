// A stream-json fixture reports a native Claude workflow, leaves a Monitor
// armed and later starts its own turn. The relay and both GPUI apps are real.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function monitors(driver) {
  const { profile, name, page, state, until, saved, press, shot, type } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  const account = await select('claude');
  const marker = '[watch-review] ' + name;
  const trace = join(profile, 'profiles', 'claude', account, 'fixture.jsonl');
  const records = () =>
    readFileSync(trace, 'utf8')
      .trim()
      .split('\n')
      .map((r) => JSON.parse(r));
  const disk = async (predicate) => {
    const due = Date.now() + 45000;
    for (;;) {
      try {
        const c = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === marker);
        if (c && predicate(c.messages)) return c;
      } catch (e) {
        if (e.code !== 'ENOENT') throw e;
      }
      assert(Date.now() < due, 'Persist ' + predicate);
      await pause(90);
    }
  };
  const keys = (s, kind) =>
    Object.keys(s.controls)
      .filter((key) => key.startsWith('work-' + kind + '-'))
      .sort((a, b) => s.controls[a][1] - s.controls[b][1]);
  const tap = async (kind, index = 0) => {
    const s = await until(
      (s) => keys(s, kind)[index] && !s.reader.glide,
      'Show ' + kind + ' ' + index,
      35000,
    );
    const key = keys(s, kind)[index];
    const [x, y, w, h] = s.controls[key];
    const [, top, , height] = s.reader.bounds;
    assert(x + w / 2 < s.width && y + h / 2 > top && y + h / 2 < top + height, 'Reach ' + kind);
    await press(key);
    await pause(210);
  };
  await type(marker);
  await press('submit');
  await until(
    (s) => s.outcome === 'running' && keys(s, 'Workflow').length && keys(s, 'Background').length,
    'Show workflow and active monitor',
    40000,
  );
  const chat = await disk((m) => m[1]?.nativeWorkflows?.runs[0]?.status === 'complete');
  const workflow = chat.messages[1].nativeWorkflows.runs[0];
  assert.equal(workflow.name, 'Inspect delivery');
  assert.equal(workflow.scriptPath, 'reviews/check.js');
  assert.equal(workflow.tokens, 55);
  assert.equal(workflow.durationMs, 3100);
  assert.deepEqual(workflow.phases, [{ index: 1, title: 'Dispatch' }]);
  assert.equal(workflow.agents.length, 1);
  assert.equal(workflow.agents[0].status, 'complete');
  assert.equal(workflow.agents[0].result, 'Three records verified.');
  const armed = records().filter((e) => e.method === 'review').at(-1);
  assert.match(armed.mailbox, /^[a-f\d-]{36}$/i);
  const release = (phase) =>
    writeFileSync(join(profile, 'tmp', armed.mailbox + '-' + phase), '', { flag: 'wx' });
  const indicator = (s) => Object.keys(s.controls).find((k) => k.startsWith('nav-status/' + chat.id + '/'));

  await tap('Workflow');
  await until((s) => keys(s, 'Updates').length === 2, 'Show agent and script');
  await tap('Updates');
  await tap('Updates', 1);
  await shot('monitor-workflow');
  await tap('Background');
  await until((s) => !keys(s, 'Updates').length && keys(s, 'Background').length, 'One panel');
  await shot('monitor-list');
  release('park');
  await until(
    (s) => s.messages === 2 && s.outcome === 'complete' && !s.running && !s.saving,
    'Leave the monitor armed',
    45000,
  );
  await disk((m) => m[1].status === 'complete');
  if (page) await press('open-nav');
  await until(
    (s) => indicator(s)?.includes('/monitor/') && !s.alerts.unseen.includes(chat.id),
    'Monitor presence without a finished alert',
    45000,
  );
  if (!page) assert.equal(keys(await state(), 'Background').length, 1);
  await shot('monitor-armed');
  if (page) await press('open-' + chat.id);
  await until((s) => !s.drawer && s.messages === 2, 'Return to monitored chat');
  release('expiry');
  const follow = await disk((m) => m[3]?.status === 'running');
  assert.equal(follow.messages[2].fromWork.kind, 'monitor');
  assert.match(follow.messages[2].blocks[0].text, /Dispatch log/);
  assert.notEqual(follow.messages[3].runId, chat.messages[1].runId);
  const source = records().find((e) => e.session === armed.session && e.method === 'expiry');
  assert.equal(follow.messages[3].runId, source.id);
  await until(
    (s) => s.messages === 4 && s.outcome === 'running' && !keys(s, 'Background').length,
    'Adopt expiry turn and retire the monitor',
    45000,
  );
  await shot('monitor-report');
  release('finish');
  await until(
    (s) => s.messages === 4 && !s.running && !s.saving && s.outcome === 'complete',
    'Finish the monitor report',
    45000,
  );
  const latest = await disk((m) => m.length === 4 && m[3].status === 'complete');
  assert.equal(latest.messages[1].id, chat.messages[1].id);
  assert.deepEqual(latest.messages[1].nativeWorkflows.runs[0], workflow);
  assert(latest.messages[3].blocks.some((b) => b.text?.includes('All deliveries arrived.')));
  assert.equal(records().filter((e) => e.session === armed.session && e.method === 'user').length, 1);
  if (page) await press('open-nav');
  await until(
    (s) => indicator(s) && !indicator(s).includes('/monitor/'),
    'Retire monitor presence',
    45000,
  );
  if (page) await press('open-' + chat.id);
  await shot('monitor-finished');
  console.log(name, 'native workflow revisions, monitor presence, expiry and report passed');
}
