import { scroller } from './scroll.mjs';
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
  const openContext = async () => {
    const s = await until(
      (s) => s.controls['model-context'] || s.controls['conversation-actions'],
      'Find chat actions',
    );
    if (!s.controls['model-context']) await press('conversation-actions');
    await press('model-context');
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
      return openContext();
    }
    if (key === 'lab-claude') {
      await press(mobile ? 'mobile-new' : 'nav-add');
      await until((s) => !s.messages && s.models, 'New chat');
      await press('location-2');
      await press('agent-' + claude);
      await until((s) => s.provider === 'claude' && !s.panel && s.models > 0, 'Switch to Claude');
      return openContext();
    }
    if (key === 'lab-share') {
      await nav();
      await press('connections');
      await press('manage-' + other);
      return press('shared-context');
    }
    return press(key);
  };
  if (process.argv.includes('--warnings')) {
    const { warnings } = await import('../src/contexts/qa/warnings.mjs');
    return warnings({
      out, press, shot, saved, input, state, until, type, page, chat,
      open: () => activate('lab-context'),
    });
  }
  const scroll = scroller({ state, page, input }, 'context-scroll');
  const keyboard = (key) =>
    mobile
      ? page.keyboard.press(
          {
            up: 'ArrowUp',
            down: 'ArrowDown',
            enter: 'Enter',
            right: 'ArrowRight',
            escape: 'Escape',
          }[key],
        )
      : input(key);
  const verifyShare = async () => {
    const deadline = Date.now() + 18000;
    while (id() === previous) {
      assert(Date.now() < deadline, 'Sharing choice did not reach v4 storage');
      await pause(75);
    }
    assert.equal(id(), previous === 'none' ? account : 'none');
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
    sourceKey: previous === account ? 'up' : 'down',
  });
  verifyOperations(out, ops);
  await until((s) => s.draft && !s.saving, 'Skill inserted into saved chat draft');
  assert.equal(saved().chats[0].messages.length, 2, 'Selecting a skill never sends it');
  console.log(
    'Verified two isolated CLI inventories, mutations, authorization, evaluation, sharing and preserved draft',
  );
}
