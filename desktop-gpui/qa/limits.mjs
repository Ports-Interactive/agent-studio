// A real GPUI profile and subprocess transport with an isolated, scripted CLI.
// Move reset deadlines in the disposable profile while all processes are closed.
import assert from 'node:assert/strict';
import { join, dirname } from 'node:path';
import { readFileSync, writeFileSync, realpathSync, existsSync } from 'node:fs';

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
  const [active] = await limit('Resume');
  await press('composer-text');
  await type('Keep this draft');
  await shutdown();
  assert(existsSync(join(profile, '.studio-qa')));
  const index = JSON.parse(readFileSync(join(profile, 'workspace.json')));
  assert.equal(index.version, 4);
  for (const entry of index.chats) {
    const path = realpathSync(join(profile, 'chats', entry.file));
    assert.equal(dirname(path), realpathSync(join(profile, 'chats')));
    const chat = JSON.parse(readFileSync(path));
    assert([active, held, off].includes(chat.id));
    chat.messages[1].autoContinue.at = new Date(Date.now() - 2000).toISOString();
    const data = Buffer.from(JSON.stringify(chat));
    entry.bytes = data.length;
    writeFileSync(path, data);
  }
  writeFileSync(join(profile, 'workspace.json'), JSON.stringify(index));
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
  await until(
    (s) => s.controls['reminder-resume-' + held] && s.controls['reminder-open-' + held],
    'Show due reset and snooze at the top of Active',
  );
  await shot('continued');
  await press('reminder-open-' + held);
  await until(
    (s) => s.controls['continue-' + second] && s.controls['reminder-open-' + held],
    'Open from reminder without clearing it',
  );
  await press('again-' + held);
  await until(
    (s) =>
      !s.saving && !s.controls['reminder-open-' + held] && s.controls['reminder-resume-' + held],
    'Snooze again without erasing the limit reminder',
  );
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
    [get(active), get(held), get(off)].map((c) => c.messages.length),
    [4, 4, 2],
  );
  console.log(
    'Planned limit, cancellation, held reminder, manual and automatic continuation, two restarts, draft preservation passed',
  );
}

export async function viewerLimits({ desktop, button, until, screen, name }) {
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
  console.log(name, 'paired GPUI cancellation, archive and History reopen passed');
}
