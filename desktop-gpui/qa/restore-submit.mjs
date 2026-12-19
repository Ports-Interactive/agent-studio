// Hold the real relay's full read after the Viewer has received a projection.
// No timer decides whether this test pressed Send before restoration finished.
import assert from 'node:assert/strict';
import { preferences } from './preferences.mjs';

const tag = (browser, action) => '[files] restore ' + browser + ' ' + action;
const scenarios = ['edit', 'visit', 'fail', 'send'];

export async function restoreSubmit(driver) {
  const { name, page, saved, state, type, press, until, shot } = driver;
  const { select, newChat } = preferences(driver);
  if (!page) {
    for (const browser of ['chromium', 'webkit']) {
      for (const action of scenarios) {
        if ((await state()).messages) await newChat();
        await select('codex');
        await type(tag(browser, action));
        await press('submit');
        await until(
          (s) => s.messages === 2 && !s.running && !s.saving && s.outcome === 'complete',
          'Prepare a conversation with saved tools',
        );
      }
    }
    await newChat();
    return;
  }

  const chats = saved().chats;
  const find = (action) => chats.find((c) => c.messages[0].blocks[0].text === tag(name, action));
  await until(
    (s) => s.chats === chats.length && s.lightChats >= scenarios.length,
    'Read the projected chats',
  );
  const read = (id) => saved().chats.find((c) => c.id === id);
  for (const action of scenarios) {
    const { id } = find(action);
    const text = 'Send once in ' + action;
    const gate = driver.relay.pauseMetadata(true, 'chats');
    try {
      if (!(await state()).drawer) await press('open-nav');
      await until((s) => s.drawer && s.controls['open-' + id], 'Locate ' + action);
      await press('open-' + id);
      await until(
        (s) => gate.pending && s.loadingChat && !s.drawer && s.messages === 2,
        'Hold saved work for ' + action,
      );
      await type(text);
      await press('submit');
      const s = await until(
        (s) => s.loadingChat && s.pendingSubmit && s.draft === text.length,
        'Keep draft while reading',
      );
      assert.equal(s.messages, 2);
      assert.equal(s.running, 0);
      if (action === 'edit') {
        await press('composer-text');
        await page.keyboard.insertText('!');
        await until((s) => !s.pendingSubmit && s.draft === text.length + 1, 'Change draft');
        await page.keyboard.press('Backspace');
        await until(
          (s) => !s.pendingSubmit && s.draft === text.length,
          'Restore the previous text',
        );
      } else if (action === 'fail') {
        gate.dropPage = true;
      } else if (action === 'visit') {
        await newChat();
      } else {
        await press('submit');
        await shot('held-submit');
      }
      assert.equal(read(id).messages.length, 2);
    } finally {
      gate.release();
    }
    if (action === 'visit') {
      await until(
        (s) => !s.loadingChat && !s.running && !s.messages && !s.draft,
        'Stay in new chat',
      );
    } else if (action === 'fail') {
      await until(
        (s) =>
          !s.pendingSubmit &&
          s.warning &&
          s.messages === 2 &&
          s.draft === text.length &&
          !s.running,
        'Failed read releases the request and keeps the draft',
      );
      await shot('read-failed');
    } else if (action === 'edit') {
      await until(
        (s) =>
          !s.loadingChat &&
          !s.running &&
          s.messages === 2 &&
          s.draft === text.length &&
          !s.pendingSubmit,
        'Keep edited draft without starting a run',
      );
    } else {
      await until(
        (s) =>
          !s.loadingChat &&
          !s.running &&
          !s.saving &&
          s.messages === 4 &&
          !s.draft &&
          s.outcome === 'complete',
        'Complete a single delayed send',
        45000,
      );
      await until(() => read(id)?.messages[3]?.status === 'complete', 'Receive the final reply');
      const { messages } = read(id);
      assert.equal(messages.length, 4);
      assert.equal(messages[2].blocks[0].text, text);
    }
  }
  for (const action of ['visit', 'edit', 'fail'])
    assert.equal(read(find(action).id).messages.length, 2);
  console.log(
    name,
    'Deferred sends respected navigation, edits, failed reads and duplicate presses',
  );
}
