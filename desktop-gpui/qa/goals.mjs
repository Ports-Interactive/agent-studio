// Drive real GPUI, subprocesses and (on mobile) a private relay. The isolated
// app-server controls the timing and content of its goal notifications.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function goals(driver) {
  const { name, saved, profile, press, type, state, shot, until, page } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  const connection = await select('codex');
  const path = join(profile, 'profiles', 'codex', connection, 'fixture.jsonl');
  const prompt = '/goal [goal-stop] Check the connection for ' + name;
  const disk = async (length, predicate = () => true) => {
    const end = Date.now() + 40000;
    for (;;) {
      try {
        const c = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
        if (c?.messages.length === length && predicate(c.messages.at(-1))) return c;
      } catch (e) {
        if (e.code !== 'ENOENT') throw e;
      }
      assert(Date.now() < end, 'Persist ' + length + ' rows at the execution computer');
      await pause(100);
    }
  };
  const done = async (length, outcome = 'complete') => {
    await until(
      (s) => s.messages === length && s.outcome === outcome && !s.saving && !s.running,
      'Finish ' + length + ' messages with ' + outcome,
      40000,
    );
    return (await disk(length, (m) => m.status === outcome)).messages.at(-1);
  };
  const send = async (text) => {
    await type(text);
    await press('submit');
  };
  const tapped = async (key) => {
    const s = await until((s) => s.controls[key], 'Show ' + key);
    const [x, y, w, h] = s.controls[key];
    assert(
      x >= 0 && y >= 0 && x + w <= s.width + 1 && y + h <= s.height + 1,
      'Keep ' + key + ' visible at ' + s.width,
    );
    await press(key);
  };
  const enterChat = async (id) => {
    if (page) await press('open-nav');
    await press('open-' + id);
    await until(
      (s) => !s.drawer && s.messages === 2 && s.outcome === 'running',
      'Restore pending goal',
    );
  };
  await send(prompt);
  await until(
    (s) => s.messages === 2 && s.outcome === 'running' && s.composition.stop && !s.saving,
    'Start a goal',
    40000,
  );
  const active = await disk(
    2,
    (m) =>
      m.goal?.status === 'active' &&
      m.blocks.some((b) => b.text?.includes('Checking the connection')),
  );
  assert.equal(active.messages[1].goal.objective, prompt.slice(6));
  assert(!(await state()).controls['goal-clear']);
  await shot('goal-active');
  await newChat();
  await send('Concurrent check on ' + name);
  await until(
    (s) =>
      s.messages === 2 && s.outcome === 'complete' && s.running === 1 && !s.controls['goal-clear'],
    'Separate conversation while goal is active',
    35000,
  );
  await enterChat(active.id);
  await pause(680);
  await press('submit');
  const stopped = await done(2, 'cancelled');
  assert.equal(stopped.goal.status, 'paused');
  assert.equal(stopped.goal.tokensUsed, 320);
  await until((s) => s.controls['goal-resume'] && s.controls['goal-clear'], 'Paused goal actions');
  const draft = 'Keep this question';
  await type(draft);
  await shot('goal-paused');
  await tapped('goal-resume');
  const resumed = await done(4);
  assert.equal(resumed.goal.status, 'complete');
  assert.equal(resumed.goal.objective, stopped.goal.objective);
  assert.equal((await state()).draft, draft.length);
  assert(!(await state()).controls['goal-resume']);
  await tapped('goal-clear');
  const cleared = await done(6);
  assert.equal(cleared.goal.cleared, true);
  assert.equal((await state()).draft, draft.length);
  assert(!(await state()).controls['goal-clear']);
  await press('submit');
  await done(8);
  assert.equal((await disk(8)).messages[6].blocks[0].text, draft);
  await send('/goal [goal-blocked] Check both journeys');
  const stalled = await done(10);
  assert.equal(stalled.goal.status, 'blocked');
  assert.equal(stalled.goal.tokenBudget, 12500);
  assert.equal(stalled.goal.tokensUsed, 2234);
  await shot('goal-stalled');
  await tapped('goal-resume');
  assert.equal((await done(12)).goal.status, 'complete');
  await tapped('goal-clear');
  assert.equal((await done(14)).goal.cleared, true);
  await send('/goal [goal-denied] Try another account');
  assert.match((await done(16, 'error')).error, /Goals unavailable/);
  await shot('goal-denied');
  const custom = 'Check the folder "route maps" and include $paths.';
  for (const [index, target] of ['', custom, '[review-denied]'].entries()) {
    await send(('/review ' + target).trim());
    const m = await done(18 + 2 * index, index === 2 ? 'error' : 'complete');
    if (index === 2) {
      // 1.x codex_chat.rs maps a refused Kind::Turn (including review/start)
      // to the safe diagnostic. The isolated trace below checks the actual refusal.
      assert.equal(
        m.error,
        'Codex could not start this reply. Check its login, model access, and CLI version.',
      );
      assert(!JSON.stringify(m).includes('Cannot open this review'));
    } else assert.match(JSON.stringify(m.blocks), /All routes checked/);
  }
  await shot('review-error');
  await send('/goal [goal-late] Pause after this turn');
  await until(
    (s) => s.messages === 24 && s.outcome === 'running' && s.composition.stop,
    'Start a second held goal',
    35000,
  );
  await disk(
    24,
    (m) =>
      m.goal?.status === 'active' &&
      m.blocks.some((b) => b.text?.includes('Checking the connection')),
  );
  await pause(680);
  await press('submit');
  await done(24, 'cancelled');
  // A provider may acknowledge Pause after the interruption has already
  // ended the stream. The user should still be able to resume explicitly.
  await shot('goal-late-pause');
  await tapped('goal-resume');
  assert.equal((await done(26)).goal.status, 'complete');
  const transcripts = readFileSync(path, 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));
  const actions = transcripts.filter(
    (r) => r.method === 'thread/goal/set' && r.objective === prompt.slice(6),
  );
  assert.equal(actions.length, 1);
  const original = actions[0].threadId;
  const goalRows = transcripts.filter(
    (r) => r.threadId === original && r.method === 'thread/goal/set',
  );
  assert(
    goalRows.some((r) => r.status === 'paused'),
    'Pause reaches native provider',
  );
  const reviews = transcripts.filter((r) => r.method === 'review/start').slice(-3);
  assert.deepEqual(
    reviews.map((r) => r.target),
    [
      { type: 'uncommittedChanges' },
      { type: 'custom', instructions: custom },
      { type: 'custom', instructions: '[review-denied]' },
    ],
  );
  assert(reviews.every((r) => r.delivery === 'inline'));
  const refused = transcripts.filter(
    (r) => r.method === 'review/refused' && r.threadId === reviews[2].threadId,
  );
  assert.equal(refused.at(-1)?.message, 'Cannot open this review');
  await shot('goal-resumed');
  console.log(
    name,
    'passed isolated concurrent goals, interruption and late pause, draft-safe resume, clear, stall, review targets and failures',
  );
}
