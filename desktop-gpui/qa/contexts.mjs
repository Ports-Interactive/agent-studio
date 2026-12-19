import { setTimeout as pause } from 'node:timers/promises';
import assert from 'node:assert/strict';
import { exerciseContexts } from '../src/contexts/qa/journey.mjs';
import { verifyOperations } from '../src/contexts/qa/fixture.mjs';

// Open the same dialogs through the real chat, account and navigation controls.
// Only the upstream CLIs and the OS clipboard are test doubles.
export async function productContexts({
  out,
  press,
  shot,
  saved,
  input,
  state,
  until,
  type,
  page,
}) {
  const mobile = Boolean(page);
  const initial = saved();
  const { fleet } = initial.meta;
  const chat = initial.chats.find((c) => c.messages[0]?.blocks[0]?.text === '[context]');
  assert(chat?.messages[1]);
  const connection = (name) =>
    fleet.connections.find((c) => c.accountId === fleet.accounts.find((a) => a.name === name).id);
  const claude = connection('Claude QA').id;
  const account = connection('Codex QA').id;
  const other = connection('Codex secondary').id;
  const choice = (c) =>
    c.sharedContextConnectionId || (c.sharedContext === 'none' ? 'none' : 'computer');
  const id = () => choice(saved().meta.fleet.connections.find((c) => c.id === other));
  const previous = id();
  const nav = async () => {
    if (mobile) await press('open-nav');
  };
  const activate = async (key) => {
    if (key === 'lab-context') {
      let frame = await state();
      if (frame.page === 'Connections') {
        if (frame.panel) await press('close-panel');
        await press('exit-connections');
        frame = await until((s) => s.page === 'Chats', 'Close Connections');
      }
      if (!frame.messages || frame.provider !== 'codex') {
        await nav();
        await press('open-' + chat.id);
      }
      await until(
        (s) => s.messages === 2 && s.provider === 'codex' && !s.saving,
        'Open saved Codex conversation',
      );
      return press('model-context');
    }
    if (key === 'lab-claude') {
      await press(mobile ? 'mobile-new' : 'nav-add');
      await until((s) => !s.messages && s.models, 'New chat');
      await press('location-2');
      await press('agent-' + claude);
      await until((s) => s.provider === 'claude' && !s.panel && s.models > 0, 'Switch to Claude');
      return press('model-context');
    }
    if (key === 'lab-share') {
      await nav();
      await press('connections');
      await press('manage-' + other);
      return press('shared-context');
    }
    return press(key);
  };
  const scroll = async (delta) => {
    const [x, y, width, height] = (await state()).controls['context-scroll'];
    const point = [x + width / 2, y + height / 2];
    if (page) {
      await page.mouse.move(...point);
      await page.mouse.wheel(0, delta);
    } else
      input(
        'wheel',
        ...point,
        -120 * Math.sign(delta) * Math.max(1, Math.round(Math.abs(delta) / 63)),
      );
    await pause(370);
  };
  const keyboard = (key) =>
    mobile
      ? page.keyboard.press(
          { down: 'ArrowDown', enter: 'Enter', right: 'ArrowRight', escape: 'Escape' }[key],
        )
      : input(key);
  const verifyShare = async () => {
    const deadline = Date.now() + 18000;
    while (id() === previous) {
      assert(Date.now() < deadline, 'Sharing choice did not reach v4 storage');
      await pause(75);
    }
    assert(['computer', 'none', account].includes(id()));
    const edited = saved().meta.fleet.connections.find((c) => c.id === other);
    assert.equal(edited.profile, 'isolated');
  };
  const clipboard = mobile && {
    read: () => page.evaluate(() => window.contextCopy),
    deny: () =>
      page.evaluate(() => {
        window.rejectCopy = true;
      }),
  };
  if (mobile)
    await page.evaluate(() => {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async (text) => {
            if (window.rejectCopy) throw Error('Denied in isolated window');
            window.contextCopy = text;
          },
        },
      });
    });
  const ops = await exerciseContexts({
    press: activate,
    until,
    shot: (name) => shot('context-' + name),
    mobile,
    keyboard,
    type,
    scroll,
    clipboard,
    verifyShare,
  });
  verifyOperations(out, ops);
  await until((s) => s.draft && !s.saving, 'Skill inserted into saved chat draft');
  assert.equal(saved().chats[0].messages.length, 2, 'Selecting a skill never sends it');
  console.log(
    'Verified two isolated CLI inventories, mutations, authorization, evaluation, sharing and preserved draft',
  );
}
