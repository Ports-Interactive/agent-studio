// A real GPUI profile and subprocess transport with an isolated, scripted CLI.
// Move reset deadlines in the disposable profile while all processes are closed.
import assert from 'node:assert/strict';
import { join, dirname } from 'node:path';
import { readFileSync, writeFileSync, realpathSync, existsSync } from 'node:fs';

// Test-only clock shift. The hidden profile has exited. Prove that
// every file is an expected fixture inside this profile before touching it.
export function advanceReset(profile, limited, plain, at = Date.now() - 2000) {
  assert(existsSync(join(profile, '.studio-qa')));
  const index = JSON.parse(readFileSync(join(profile, 'workspace.json')));
  assert.equal(index.version, 4);
  const changes = [];
  for (const entry of index.chats) {
    const path = realpathSync(join(profile, 'chats', entry.file));
    assert.equal(dirname(path), realpathSync(join(profile, 'chats')));
    const chat = JSON.parse(readFileSync(path));
    if (chat.id === plain) {
      assert.equal(chat.messages[1].autoContinue, undefined);
      continue;
    }
    assert(limited.includes(chat.id));
    assert(chat.messages[1].autoContinue.at);
    chat.messages[1].autoContinue.at = new Date(at).toISOString();
    const data = Buffer.from(JSON.stringify(chat));
    entry.bytes = data.length;
    changes.push([path, data]);
  }
  assert.equal(changes.length, limited.length);
  for (const [path, data] of changes) writeFileSync(path, data);
  writeFileSync(join(profile, 'workspace.json'), JSON.stringify(index));
}

export async function seedPairedLimits({ profile, send, press, until, saved, shutdown, start }) {
  const ids = [];
  for (const browser of ['chromium', 'webkit']) {
    await press('nav-add');
    await until((s) => !s.messages && !s.draft, 'Create held chat for ' + browser);
    const text = 'Reset ' + browser + ' [limit]';
    await send(text);
    await until(
      (s) =>
        !s.running &&
        !s.saving &&
        s.outcome === 'error' &&
        Object.keys(s.controls).some((id) => id.startsWith('cancel-auto-')),
      'Wait for reset plan',
    );
    const chat = saved().chats.find((c) => c.messages[0].blocks[0].text === text);
    assert(chat?.messages[1].autoContinue.at);
    ids.push(chat.id);
    await press('actions-' + chat.id);
    await press('snoozes');
    await until(
      (s) => !s.saving && !s.panel && !s.controls['open-' + chat.id],
      'Snooze and hold the limited chat',
    );
    assert(saved().chats.find((c) => c.id === chat.id).messages[1].autoContinue.held);
    assert(saved().meta.snoozes.some((e) => e.conversationId === chat.id));
  }
  await shutdown();
  advanceReset(profile, ids);
  await start();
  await until(
    (s) => ids.every((id) => s.controls['dismiss-limit-' + id]),
    'Expose both due holds before pairing',
  );
}

export async function limits({ profile, shot, send, press, type, start, shutdown, saved, until }) {
  const get = (id) => saved().chats.find((c) => c.id === id);
  async function limit(label) {
    await send(label + ' [limit]');
    await until(
      (s) =>
        !s.running &&
        !s.saving &&
        s.outcome === 'error' &&
        Object.keys(s.controls).some((k) => k.startsWith('cancel-auto-')),
      'Wait for a planned continuation',
    );
    const chat = saved().chats.find((c) => c.messages[0].blocks[0].text.startsWith(label));
    const reply = chat.messages[1];
    assert.match(reply.usageLimit.text, /usage limit/);
    assert(
      Number.isFinite(Date.parse(reply.autoContinue.at)) &&
        Date.parse(reply.autoContinue.at) > Date.now(),
    );
    return [chat.id, reply.id];
  }
  const [off, first] = await limit('Cancel');
  await shot('scheduled');
  await press('cancel-auto-' + first);
  await until((s) => !s.saving && !s.controls['cancel-auto-' + first], 'Cancel reset');
  assert.equal(get(off).messages[1].autoContinue.off, true);
  await press('nav-add');
  await until((s) => !s.messages, 'New conversation');
  const [held, second] = await limit('Hold');
  await press('actions-' + held);
  await press('snoozes');
  await until(
    (s) => !s.panel && !s.saving && s.controls['actions-' + off],
    'Select the adjacent chat in the same folder',
  );
  assert.equal(get(held).archived, true);
  assert.equal(get(held).messages[1].autoContinue.held, true);
  assert(saved().meta.snoozes.some((e) => e.conversationId === held && e.lastMessageId === second));
  await press('nav-add');
  await until((s) => !s.messages, 'New conversation again');
  await send('Plain reminder');
  await until(
    (s) => !s.running && !s.saving && s.messages === 2 && s.outcome === 'complete',
    'Finish a chat without a limit',
  );
  const plain = saved().chats.find((c) => c.messages[0].blocks[0].text === 'Plain reminder').id;
  await press('actions-' + plain);
  await press('snoozes');
  await until((s) => !s.panel && !s.saving && !s.controls['open-' + plain], 'Snooze plain chat');
  assert(saved().meta.snoozes.some((e) => e.conversationId === plain));
  await press('nav-add');
  await until((s) => !s.messages, 'Create chat for dismissal');
  const [dismiss] = await limit('Dismiss');
  await press('actions-' + dismiss);
  await press('snoozes');
  await until(
    (s) => !s.panel && !s.saving && !s.controls['open-' + dismiss],
    'Hold until dismissal',
  );
  assert.equal(get(dismiss).messages[1].autoContinue.held, true);
  assert(saved().meta.snoozes.some((e) => e.conversationId === dismiss));
  await press('nav-add');
  await until((s) => !s.messages, 'Create chat to resume');
  const [active] = await limit('Resume');
  await press('composer-text');
  await type('Keep this draft');
  await shutdown();
  advanceReset(profile, [active, held, off, dismiss], plain);
  await start();
  await until((s) => !s.messages && !s.draft, 'Background continuation keeps the new chat open');
  await press('open-' + active);
  await until(
    (s) =>
      !s.saving && !s.running && s.messages === 4 && s.outcome === 'complete' && s.draft === 15,
    'Resume once and preserve the unsent draft',
  );
  const resumed = get(active);
  assert.equal(resumed.messages[2].sentBy, 'limit');
  assert.equal(resumed.messages[2].blocks[0].text, 'Continue where you left off.');
  assert.equal(get(off).messages.length, 2);
  assert.equal(get(held).messages.length, 2);
  let ready;
  await until((s) => {
    ready = s;
    return (
      s.controls['reminder-resume-' + held] &&
      s.controls['reminder-open-' + held] &&
      s.controls['reminder-open-' + plain] &&
      s.controls['dismiss-limit-' + dismiss]
    );
  }, 'Show distinct due resets and the ordinary snooze at the top of Active');
  for (const id of [held, dismiss]) {
    assert(ready.controls['reminder-limit-' + id]);
    assert(!ready.controls['again-' + id]);
    assert(!ready.controls['reminder-chat-' + id]);
  }
  assert(ready.controls['again-' + plain]);
  assert(!ready.controls['reminder-resume-' + plain]);
  await shot('continued');
  await press('dismiss-limit-' + dismiss);
  await until(
    (s) =>
      !s.saving &&
      !s.controls['reminder-open-' + dismiss] &&
      !s.controls['reminder-chat-' + dismiss],
    'Dismissing a reset also clears its due snooze',
  );
  assert.equal(get(dismiss).messages[1].autoContinue.off, true);
  assert(!saved().meta.snoozes.some((e) => e.conversationId === dismiss));
  await press('reminder-open-' + plain);
  await until(
    (s) => s.messages === 2 && s.outcome === 'complete' && s.controls['again-' + plain],
    'Opening a plain reminder preserves Snooze again',
  );
  await press('again-' + plain);
  await until(
    (s) =>
      !s.saving && !s.controls['reminder-open-' + plain] && s.controls['reminder-resume-' + held],
    'Snooze again without erasing another limit reminder',
  );
  assert(saved().meta.snoozes.some((e) => e.conversationId === plain));
  await press('reminder-open-' + held);
  await until(
    (s) => s.controls['continue-' + second] && s.controls['reminder-open-' + held],
    'Open from reminder without clearing it',
  );
  assert(saved().meta.snoozes.some((e) => e.conversationId === held));
  await press('History');
  await press('open-' + held);
  await until((s) => s.controls['continue-' + second], 'Show held reset');
  await shot('held');
  await press('continue-' + second);
  await until(
    (s) => !s.saving && !s.running && s.messages === 4 && s.outcome === 'complete',
    'Resume by explicit action',
  );
  assert.equal(get(held).messages[2].sentBy, 'limit');
  assert.equal(get(held).archived, false);
  assert(!saved().meta.snoozes?.some((e) => e.conversationId === held));
  await shutdown();
  await start();
  await press('History');
  await press('open-' + active);
  await until(
    (s) => !s.saving && !s.running && s.messages === 4 && s.draft === 15,
    'Restore after second restart',
  );
  assert.deepEqual(
    [get(active), get(held), get(off), get(plain), get(dismiss)].map((c) => c.messages.length),
    [4, 4, 2, 2, 2],
  );
  console.log(
    'Planned limit, cancellation, held reminder, manual and automatic continuation, two restarts, draft preservation passed',
  );
}

export async function viewerLimits({ desktop, page, button, until, screen, name }) {
  const before = new Set(desktop.saved().chats.map((c) => c.id));
  await desktop.press('nav-add');
  await desktop.until((s) => !s.messages && !s.draft, 'Create chat for ' + name);
  await desktop.send('Across computers ' + name + ' [limit]');
  await desktop.until(
    (s) =>
      !s.running &&
      !s.saving &&
      s.outcome === 'error' &&
      Object.keys(s.controls).some((k) => k.startsWith('cancel-auto-')),
    'Await planned continuation on desktop',
  );
  const chat = desktop.saved().chats.find((c) => !before.has(c.id));
  const reply = chat.messages[1];
  assert(reply.autoContinue.at);
  await button('open-nav');
  const conflict = desktop
    .saved()
    .chats.find((c) => c.messages[0].blocks[0].text === 'Reset ' + name + ' [limit]');
  assert(conflict?.archived && conflict.messages[1].autoContinue.held);
  assert(desktop.saved().meta.snoozes.some((e) => e.conversationId === conflict.id));
  const dismiss = 'dismiss-limit-' + conflict.id;
  const marker = 'reminder-limit-' + conflict.id;
  const due = await until(
    (s) => s.controls[dismiss] && s.controls[marker],
    'Show the due reset in front of Active',
  );
  assert(!due.controls['reminder-chat-' + conflict.id]);
  assert(!due.controls['again-' + conflict.id]);
  let right = 0;
  for (const key of ['reminder-open-' + conflict.id, 'reminder-resume-' + conflict.id, dismiss]) {
    const [x, , w, h] = due.controls[key];
    assert(
      x >= right && w >= 44 && h >= 44 && x + w <= due.width,
      'Distinct, visible phone targets for ' + key,
    );
    right = x + w;
  }
  await screen('limited-conflict');
  await button(dismiss);
  await until(
    (s) => !s.saving && s.drawer && !s.controls[dismiss] && !s.controls['again-' + conflict.id],
    'Dismiss both on phone',
  );
  await desktop.until(
    (s) => !s.saving && !s.controls[dismiss] && !s.controls['again-' + conflict.id],
    'Return combined dismissal to desktop',
  );
  const cleared = desktop.saved();
  assert(cleared.chats.find((c) => c.id === conflict.id).messages[1].autoContinue.off);
  assert(!cleared.meta.snoozes?.some((e) => e.conversationId === conflict.id));
  await until((s) => s.controls['open-' + chat.id], 'Phone lists the limited chat');
  await screen('limited-active');
  await button('open-' + chat.id);
  const cancel = 'cancel-auto-' + reply.id;
  await until(
    (s) => s.outcome === 'error' && s.controls[cancel] && !s.drawer,
    'Phone reads usage limit',
  );
  await screen('limited');
  await button(cancel);
  await until((s) => !s.controls[cancel] && !s.saving, 'Cancel on phone');
  await desktop.until(
    (s) => !s.controls[cancel] && !s.saving && s.outcome === 'error',
    'Return cancellation to the owning desktop',
  );
  const saved = desktop.saved().chats.find((c) => c.id === chat.id);
  assert.equal(saved.messages.length, 2);
  assert.equal(saved.messages[1].autoContinue.off, true);
  await button('open-nav');
  await button('archive-' + chat.id);
  await until((s) => !s.drawer || !s.controls['open-' + chat.id], 'Move to history');
  await desktop.until(
    (s) => !s.saving && !s.controls['open-' + chat.id],
    'Desktop receives the move',
  );
  assert.equal(desktop.saved().chats.find((c) => c.id === chat.id).archived, true);
  await button('History');
  await button('open-' + chat.id);
  await until(
    (s) => s.messages === 2 && !s.controls[cancel] && !s.drawer,
    'Phone reopens the cancelled chat',
  );
  await button('open-nav');
  await screen('limited-history');
  const prior = desktop.saved().chats.length;
  const target = 'open-' + conflict.id;
  const keep = 'open-' + chat.id;
  await desktop.press('History');
  await desktop.until(
    (s) => s.controls[target] && s.controls[keep],
    'Find both archived conversations on desktop',
  );
  const held = await until(
    (s) => s.drawer && s.controls[target] && s.controls[keep],
    'Find both archived conversations on phone',
  );
  if (name === 'chromium') {
    const session = await page.context().newCDPSession(page);
    const [x, y, width, h] = held.controls[target];
    await session.send('Input.dispatchTouchEvent', {
      type: 'touchStart',
      touchPoints: [{ x: x + width / 2, y: y + h / 2 }],
    });
    await until((s) => s.panel && s.controls.delete, 'Long press a conversation on the phone');
    await session.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await button('delete');
    await until((s) => s.controls.confirm && s.controls.cancel, 'Confirm deletion on the phone');
    await screen('limit-delete');
    await button('confirm');
  } else {
    await desktop.press('actions-' + conflict.id);
    await desktop.press('delete');
    await desktop.until((s) => s.controls.confirm && s.controls.cancel, 'Confirm desktop deletion');
    await desktop.press('cancel');
    await desktop.until(
      (s) => !s.panel && s.controls[target] && s.chats === prior,
      'Cancelled deletion keeps the chat',
    );
    await desktop.press('actions-' + conflict.id);
    await desktop.press('delete');
    await desktop.press('confirm');
  }
  const removed = (s) =>
    !s.panel && !s.saving && s.chats === prior - 1 && !s.controls[target] && s.controls[keep];
  await desktop.until(removed, 'Receive and save just the explicit deletion on the desktop');
  await until(removed, 'Receive only the explicit deletion on the phone');
  assert(!desktop.saved().chats.some((c) => c.id === conflict.id));
  assert(desktop.saved().chats.some((c) => c.id === chat.id && c.messages[1].autoContinue.off));
  console.log(
    name,
    'combined reset and snooze, cancellation, history and explicit deletion passed',
  );
}
