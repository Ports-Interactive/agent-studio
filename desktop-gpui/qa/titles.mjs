import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, readFileSync, realpathSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

// Lose the disposable window with a title still in flight. Reproduce the
// on-disk instant between the completed reply and queue reconciliation.
export async function interruptedTitle({ profile, until, interrupt, start, saved, send, shot, press }) {
  const prompt = '[interrupted-title] A new orchard';
  const text = 'Continue taking notes';
  const waiting = join(profile, '.naming');
  assert(!existsSync(waiting));
  assert(existsSync(join(profile, '.studio-qa')));
  try {
    await send(prompt);
    await until(
      (s) => s.outcome === 'complete' && !s.saving && s.naming === 1 && existsSync(waiting),
      'Complete the reply during the title request',
    );
    await shot('naming-in-flight');
    await interrupt();
  } finally {
    if (existsSync(waiting)) unlinkSync(waiting);
  }
  const disk = saved();
  assert.equal(disk.chats.length, 1);
  const [chat] = disk.chats;
  assert.equal(chat.titleStatus, 'pending');
  assert.equal(chat.messages[1].status, 'complete');
  assert.equal(chat.title, prompt);
  const conn = disk.meta.fleet.connections.find((c) => c.id === chat.settings.connectionId);
  assert(conn?.environmentId);
  const filename = join(profile, 'workspace.json');
  assert.equal(realpathSync(filename), filename);
  const manifest = JSON.parse(readFileSync(filename, 'utf8'));
  assert(!manifest.rest.queuedMessages?.length);
  manifest.rest.queuedMessages = [
    { id: randomUUID(), conversationId: chat.id, text, from: conn.environmentId, at: new Date().toISOString() },
  ];
  writeFileSync(filename, JSON.stringify(manifest));

  await start();
  await until((s) => {
    if (!s.ready || s.saving || s.running) return false;
    const persisted = saved();
    return !persisted.meta.queuedMessages?.length && persisted.chats[0].messages.length === 4;
  }, 'Dispatch the queued follow-up in the background');
  let active = false;
  await until((s) => {
    active = Boolean(s.controls['open-' + chat.id]);
    return active || s.controls['nav-empty'];
  }, 'Show replies from this launch or the previous one');
  if (!active) await press('History');
  await press('open-' + chat.id);
  await until(
    (s) => !s.saving && s.messages === 4 && s.outcome === 'complete' && !s.naming && !s.running,
    'Resume the queued message after an interrupted title',
  );
  const next = saved();
  assert.equal(next.chats.length, 1);
  const [after] = next.chats;
  assert.equal(after.id, chat.id);
  assert.equal(after.titleStatus, 'fallback');
  assert.equal(after.title, prompt);
  assert.equal(after.titleSource, undefined);
  assert.equal(after.messages.length, 4);
  assert.deepEqual(after.messages.slice(0, 2), chat.messages);
  assert.equal(after.messages[2].blocks[0].text, text);
  assert.equal(after.messages[3].status, 'complete');
  assert(!next.meta.queuedMessages?.length);
  assert(!existsSync(waiting), 'The window must not regenerate the interrupted title');
  await shot('naming-recovered');
  console.log('Interrupted title fell back, preceding turn unchanged, queued follow-up ran once');
}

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
