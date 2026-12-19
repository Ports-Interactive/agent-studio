import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

// The synthetic CLI speaks the restricted "exec" protocol over pipes. The
// production host parses the title. Viewer changes travel over a real relay.
export async function titles({ name, press, until, state, saved, shot, send, type }) {
  const current = (prompt) => saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === prompt);
  const good = 'Notes on fruit trees from ' + name;
  const turn = async (prompt, first = false) => {
    if (!first) {
      await press('nav-add');
      await until((s) => !s.messages && s.models && !s.draft, 'New Codex conversation');
    }
    await send(prompt);
    await until(
      (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving,
      'Receive chat response',
    );
  };
  const waitTitle = async (prompt, status) => {
    const deadline = Date.now() + 25000;
    for (;;) {
      const chat = current(prompt);
      if (chat?.titleStatus === status) return chat;
      assert(Date.now() < deadline, 'Expected ' + status + ', found ' + chat?.titleStatus);
      await pause(100);
    }
  };
  if (name !== 'desktop') {
    if ((await state()).controls.expand) {
      await press('expand');
      await until((s) => !s.controls.expand, 'Expand phone controls');
    }
    await press('model');
    // Index zero follows the CLI and stores an empty model, even when the
    // label shows "Fixture". Pick its explicit catalog row instead.
    await until((s) => s.controls['model-item-1'], 'Open remote model list');
    await press('model-item-1');
    await until(
      (s) => !s.controls['model-item-1'] && s.composition.modelIndex === 1,
      'Use the first discovered model',
    );
  }
  await turn(good, true);
  const chat = await waitTitle(good, 'generated');
  assert.equal(chat.title, 'Orchard notes');
  assert.deepEqual(chat.titleSource, { provider: 'codex', model: 'gpt-5.6-luna' });
  assert.equal(chat.messages[0].blocks[0].text, good);
  assert.equal(chat.messages[1].settings.model, 'fixture');
  if (name !== 'desktop') {
    await press('open-nav');
    await until((s) => s.controls['open-' + chat.id], 'Show new remote title');
    await shot('title-generated');
    return;
  }
  const bad = '[invalid-title] Two lines';
  await turn(bad);
  const fallback = await waitTitle(bad, 'fallback');
  assert.equal(fallback.title, bad);
  assert.equal(fallback.titleSource, undefined);
  const slow = '[slow-title] These notes';
  await turn(slow);
  const pending = await waitTitle(slow, 'pending');
  await press('actions-' + pending.id);
  await press('rename');
  await until((s) => s.controls['save-panel'], 'Rename during title request');
  await type(' are mine');
  await press('save-panel');
  await until((s) => !s.panel && !s.saving, 'Save manual title');
  const manual = await waitTitle(slow, 'generated');
  assert.equal(manual.title, slow + ' are mine');
  assert(!manual.titleSource);
  await until((s) => s.naming === 0 && !s.saving, 'Wait for delayed title to finish');
  assert.equal(current(slow).title, manual.title);
  assert(!current(slow).titleSource);
  await shot('title-generated');
  assert.equal((await state()).chats, 3);
}
