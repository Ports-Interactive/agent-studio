// Change the next model during a live, rerouted turn. Confirm the saved reply
// and the app-server requests independently on the desktop and each Viewer.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function snapshot(driver) {
  const { name, page, profile, input, state, until, press, type, saved, shot } = driver;
  const { newChat, select } = preferences(driver);
  if ((await state()).messages) await newChat();
  const account = await select('codex');
  const marker = '[reroute-reply] ' + name;
  const disk = async (matches) => {
    const expires = Date.now() + 40000;
    for (;;) {
      try {
        const chat = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === marker);
        if (chat && matches(chat)) return chat;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      assert(Date.now() < expires, 'Expected snapshot on execution computer: ' + matches);
      await pause(100);
    }
  };
  const expand = async () => {
    if ((await state()).controls.expand) await press('expand');
    await until((s) => s.controls.model && s.models === 3 && !s.panel, 'Open the model controls');
  };
  const choose = async (index) => {
    await expand();
    if ((await state()).composition.modelIndex === index) return;
    await press('model');
    await until((s) => s.controls['model-item-' + index], 'Catalog page ' + index);
    await press('model-item-' + index);
    await until((s) => s.composition.modelIndex === index && !s.panel, 'Select model');
  };
  const checkFast = async (pressed) => {
    if (page) {
      const fast = page.getByRole('button', { name: 'Fast mode', exact: true, pressed });
      await fast.waitFor({ timeout: 8000 });
      assert.equal(await fast.getAttribute('aria-pressed'), String(pressed));
    }
    await shot('model-fast-' + (pressed ? 'on' : 'off'));
  };
  await choose(1);
  if (!(await state()).fast) await press('fast-mode');
  await until((s) => s.fast, 'Fast mode on');
  await checkFast(true);
  await press('effort');
  await until((s) => s.controls['level-3'], 'Open reasoning');
  await press('level-3');
  await until((s) => s.composition.level === 'high', 'Set High');
  if (page) await page.keyboard.press('Escape');
  else input('escape');
  await until((s) => !s.panel, 'Return to composition');
  await type(marker);
  await press('submit');
  await until((s) => s.messages === 2 && s.outcome === 'running' && !s.saving, 'Start turn');
  const initial = (await disk((c) => c.messages[1]?.rerouted)).messages[1];
  assert.equal(initial.modelName, 'Fixture');
  assert.equal(initial.settings.model, 'fixture');
  assert.equal(initial.settings.fastMode, true);
  assert.equal(initial.settings.reasoning, 'high');
  assert.equal(initial.settings.connectionId, account);
  assert.deepEqual(initial.rerouted, {
    from: 'fixture',
    to: 'gpt-fixture-alternative',
    reason: 'capacity',
  });
  await expand();
  await press('fast-mode');
  await until((s) => !s.fast, 'Choose standard speed for the next turn');
  await checkFast(false);
  await choose(2);
  await until((s) => !s.controls['fast-mode'] && !s.saving, 'Hide incompatible settings');
  await shot('model-rerouted');
  await type('Finish the first turn');
  await until((s) => s.controls.steer, 'Keep access to the current turn');
  await press('steer');
  await until((s) => s.outcome === 'complete' && !s.draft && !s.running, 'Finish original turn');
  await type('Use the next model');
  await press('submit');
  await until(
    (s) => s.messages === 4 && s.outcome === 'complete' && !s.saving,
    'Finish the second turn',
    30000,
  );
  const final = await disk((c) => c.messages[3]?.status === 'complete');
  const [, first, , second] = final.messages;
  assert.equal(first.id, initial.id);
  assert.equal(first.modelName, initial.modelName);
  assert.equal(first.executionLabel, initial.executionLabel);
  assert.match(first.executionLabel, /^Codex QA · .+ \/ .+$/);
  assert.deepEqual(first.settings, initial.settings);
  assert.deepEqual(first.rerouted, initial.rerouted);
  assert.equal(first.steering.length, 1);
  assert.equal(second.settings.model, 'fixture-2');
  assert.equal(second.modelName, 'Next page');
  assert.equal(second.rerouted, undefined);
  assert.equal(second.settings.fastMode, false);
  const requests = readFileSync(
    join(profile, 'profiles', 'codex', account, 'fixture.jsonl'),
    'utf8',
  )
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line))
    .filter((v) => v.method === 'turn/start');
  const [a, b] = requests.slice(-2);
  assert.equal(a.threadId, b.threadId);
  assert.equal(a.model, 'fixture');
  assert.equal(a.effort, 'high');
  assert.equal(a.collaborationEffort, 'high');
  assert.equal(a.speed, 'fast');
  assert.equal(b.model, 'fixture-2');
  assert.equal(b.speed, 'default');
  await shot('model-switched');
  console.log(name, 'passed reported reroute, next model, Fast, reasoning and retained request');
}
