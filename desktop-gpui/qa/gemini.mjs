// JSON-RPC runs in the isolated ACP process. Inspect both its input trace
// and the eventual v4 record instead of relying on a success banner.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { placed } from './position.mjs';
import { preferences } from './preferences.mjs';

export async function gemini(driver) {
  const { name, page, profile, saved, state, press, input, type, shot, until } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  const connection = await select('gemini');
  const path = join(profile, 'home', '.gemini', 'agent-studio', connection, 'fixture.jsonl');
  const records = () =>
    readFileSync(path, 'utf8')
      .trim()
      .split('\n')
      .map((row) => JSON.parse(row));
  const prompt = '[gemini-plan] ' + name;
  const disk = async (count, outcome, ready = () => true) => {
    const limit = Date.now() + 45000;
    for (;;) {
      try {
        const c = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
        if (
          c?.messages.length === count &&
          c.messages.at(-1).status === outcome &&
          ready(c.messages.at(-1))
        )
          return c;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      assert(Date.now() < limit, 'Persist message ' + count + ' with ' + outcome);
      await pause(75);
    }
  };
  const settled = async (n, outcome = 'complete') => {
    await until(
      (s) => s.messages === n && s.outcome === outcome && !s.running && !s.saving,
      'Resolve message ' + n + ' with ' + outcome,
      45000,
    );
    return (await disk(n, outcome)).messages;
  };
  const send = async (text) => {
    await type(text);
    await press('submit');
  };

  await type(prompt);
  if (!(await state()).plan) {
    await press('plan-mode');
    await until((s) => s.controls['mode-plan'], 'Open mode menu');
    await press('mode-plan');
  }
  await until((s) => s.plan && !s.saving, 'Choose Plan');
  await press('submit');
  const proposal = (await settled(2))[1];
  assert.equal(proposal.settings.connectionId, connection);
  assert.equal(proposal.settings.planMode, true);
  assert.equal(proposal.proposedPlans.length, 1);
  assert(proposal.proposedPlans[0].complete);
  assert.equal(
    proposal.proposedPlans[0].text,
    '# Garden layout\n\n1. Measure the beds.\n2. Review the drawing.',
  );
  assert.deepEqual(
    proposal.plan.steps.map((step) => step.title),
    ['Inspect the input', 'Write the outline'],
  );
  assert(proposal.blocks.some((b) => b.type === 'reasoning' && b.text === 'Review the approach.'));
  assert(proposal.blocks.some((b) => b.type === 'markdown' && b.text === 'Review the plan.'));
  const started = records()
    .filter((r) => r.method === 'session/new')
    .at(-1);
  assert(started.servers > 0);
  const events = () => records().filter((r) => r.session === started.session);
  const modes = () =>
    events()
      .filter((r) => r.method === 'session/set_mode')
      .map((r) => r.mode);
  assert.equal(modes().at(-1), 'plan');
  // 1.x reserves the direct implementation action for Codex. Gemini
  // keeps the review artifact and requires explicitly returning to Build.
  assert(!(await state()).controls['implement-plan']);
  await shot('gemini-plan');
  await type('Please implement the plan.');
  await press('plan-mode');
  await until((s) => s.controls['mode-build'], 'Open the mode picker after the proposal');
  await press('mode-build');
  await until((s) => !s.plan && !s.saving, 'Change to Build');
  await press('submit');
  const built = await settled(4);
  assert.equal(built[2].blocks[0].text, 'Please implement the plan.');
  assert(!built[3].settings.planMode);
  assert.equal(modes().at(-1), 'accept-edits');
  assert(!(await state()).controls['implement-plan']);
  await shot('gemini-implemented');

  // A steer is a second ACP prompt contributing its own usage to one turn.
  await send('[hold] ' + name);
  await until((s) => s.messages === 6 && s.outcome === 'running', 'Run a held turn', 45000);
  // The viewer can show the pending turn before the host has claimed it.
  // Only an ACP progress event proves the steering receiver is installed.
  const waiting = (m) => m.blocks.some((b) => b.text === 'Waiting for input');
  await disk(6, 'running', waiting);
  const direction = 'Include the east side';
  await type(direction);
  await until((s) => s.composition.steer, 'Steer the held turn', 45000);
  const formPrompt = '[form] ' + name;
  const held = page ? driver.relay.pauseSteerResponse() : null;
  try {
    await press('steer');
    if (held) await until(() => held.pending, 'Hold the steering acknowledgement');
    const steered = (await settled(6))[5];
    assert.equal(steered.steering.length, 1);
    assert.equal(steered.steering[0].text, direction);
    assert.equal(steered.usage.input, 200);
    assert.equal(steered.usage.output, 40);
    assert.equal(steered.usage.reasoningOutput, 10);
    assert.equal(events().filter((e) => e.steer).length, 1);
    assert.equal((await state()).draft, 0);
    await shot('gemini-steered');
    if (held) assert.equal(held.status, undefined);
    await type(formPrompt);
  } finally {
    held?.release();
  }
  if (held) {
    await until(() => held.status >= 200 && held.status < 300, 'Release the delayed receipt');
    await until((s) => !s.saving && s.composition.send, 'Keep the next prompt usable');
    assert.equal((await state()).draft, formPrompt.length);
  }
  await press('submit');
  await until(
    (s) => s.messages === 8 && !s.reader?.glide && s.controls['interview-field-0'],
    'Open an ACP form on the original connection',
    45000,
  );
  await placed(until, 'interview-accept');
  await press('interview-accept');
  await until((s) => s.controls['interview-error'], 'Require a choice');
  await placed(until, 'interview-field-0');
  await press('interview-field-0');
  await pause(180);
  await shot('gemini-choices');
  if (page) {
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
  } else {
    input('end');
    input('enter');
  }
  await until((s) => !s.controls['interview-error'], 'Select Blue');
  await placed(until, 'interview-accept', (s) => !s.controls['interview-error']);
  await press('interview-accept');
  const form = (await settled(8))[7];
  assert.equal(form.elicitations[0].status, 'accepted');
  assert.equal(events().filter((e) => e.method === 'accepted').length, 1);
  assert.doesNotMatch(JSON.stringify(form), /Choose a color|requestedSchema|Blue/);

  await send('[hold] cancel ' + name);
  await until(
    (s) =>
      s.messages === 10 &&
      s.outcome === 'running' &&
      s.composition.stop &&
      events().filter((e) => e.method === 'session/prompt').length === 6,
    'Ready for Stop',
    45000,
  );
  await disk(10, 'running', waiting);
  // Stop intentionally ignores a second click in the first 500 ms.
  await pause(650);
  await press('submit');
  await settled(10, 'cancelled');
  assert.equal(events().filter((e) => e.method === 'session/cancel').length, 1);
  await shot('gemini-cancelled');
  await send('[gemini-limit] ' + name);
  const limited = (await settled(12, 'error'))[11];
  assert.equal(limited.usageLimit.text, 'You have exhausted your quota on this model.');
  await shot('gemini-quota');
  await send('Try the outline again');
  const recovered = (await settled(14))[13];
  assert(recovered.blocks.some((b) => b.type === 'markdown' && b.text === 'Gemini answer'));
  assert.equal(events().filter((e) => e.method === 'session/prompt').length, 8);
  await shot('gemini-recovered');
  console.log(
    name,
    'ACP plan, reasoning, Build, steer, usage, form, Stop and quota recovery passed',
  );
}
