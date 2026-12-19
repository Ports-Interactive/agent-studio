// First use of the paired Viewer has no execution location. The desktop
// has its own local installation. Exercise both with the same isolated host.
import assert from 'node:assert/strict';

function findReply(saved, prompt) {
  const { chats, meta } = saved();
  const found = chats.filter((c) => c.messages[0]?.blocks?.[0]?.text === prompt);
  assert.equal(found.length, 1);
  const [chat] = found;
  const connection = meta.fleet.connections.find((c) => c.id === chat.settings.connectionId);
  const env = meta.fleet.environments.find((e) => e.id === connection.environmentId);
  assert.equal(chat.location.computerId, env.computerId);
  assert.equal(chat.location.environmentId, env.id);
  assert.equal(chat.location.path, '');
  assert.equal(chat.messages[1].settings.connectionId, connection.id);
  assert.equal(chat.messages[1].status, 'complete');
  assert(chat.messages[1].blocks.some((b) => b.type === 'markdown' && b.text === 'Codex answer'));
  return connection.id;
}

export async function firstDesktop({ send, until, shot, saved, press, type, input, raw, state }) {
  await until(
    (s) =>
      s.composition.scratch &&
      s.composition.projectsReady &&
      s.composition.placed &&
      !s.composition.project &&
      !s.controls['missing-location'] &&
      s.auth === 'ready',
    'Open on the local installation in Standalone',
  );
  await until(
    (s) => s.controls['screen-count-0'],
    'Read the local Screens count before opening its tab',
  );
  await shot('first-send-desktop');
  const rows = (s) => Object.keys(s.controls).filter((key) => /^open-[a-f0-9-]{36}$/i.test(key));
  await press('composer-text');
  await type('A');
  await until(
    (s) => s.composition.scratches === 1 && rows(s).length === 1,
    'Show a draft row after the first scratch keystroke',
  );
  const [scratch] = rows(state());
  const revision = state().navigation.draftLayout;
  await press('nav-search');
  await raw('urora');
  await until(
    (s) => s.controls['clear-search'] && !s.navigation.searching && !rows(s).length,
    'The scratch does not yet match the sidebar query',
  );
  await press('composer-text');
  await type('urora');
  await until(
    (s) => !s.navigation.searching && s.controls[scratch],
    'Editing the scratch title updates the filtered sidebar',
  );
  assert.equal(state().navigation.draftLayout, revision);
  await shot('first-send-scratch-match');
  input('selectall');
  input('backspace');
  await until(
    (s) => !s.draft && !s.composition.scratches && !rows(s).length,
    'Removing a scratch title also removes its row',
  );
  assert(state().navigation.draftLayout > revision);
  await press('clear-search');
  await until((s) => !s.controls['clear-search'] && !rows(s).length, 'Clear filter after discard');
  const prompt = 'First message on this computer';
  await send(prompt);
  await until(
    (s) => s.messages === 2 && s.outcome === 'complete' && !s.saving,
    'First desktop reply',
  );
  findReply(saved, prompt);
  const chat = 'open-' + saved().chats.find((c) => c.messages[0]?.blocks?.[0]?.text === prompt).id;
  const before = state().navigation.draftLayout;
  await press('composer-text');
  await type('R');
  await until(
    (s) => s.draft === 1 && !s.composition.scratches && s.controls[chat],
    'Drafting a reply keeps the existing conversation row',
  );
  assert.deepEqual(rows(state()), [chat]);
  assert.equal(state().navigation.draftLayout, before);
  input('backspace');
  await until(
    (s) => !s.draft && !s.composition.scratches && !s.saving && s.controls[chat],
    'Clearing a reply keeps its conversation in place',
  );
  assert.deepEqual(rows(state()), [chat]);
  assert.equal(state().navigation.draftLayout, before);
}

export async function firstViewer({ desktop, name, page, button, type, screen, until }) {
  const count = desktop.saved().chats.length;
  const prompt = 'First message from ' + name;
  const unplaced = (s) =>
    s.ready &&
    s.available === 4 &&
    s.composition?.projectsReady &&
    s.controls['missing-location'] &&
    !s.controls['offline-computer'] &&
    !s.controls.fix &&
    s.composition.scratch &&
    !s.composition.placed &&
    s.auth === 'pending' &&
    !s.composition.send &&
    s.chats === count;
  await until(unplaced, 'New Viewer awaits a location and account', 30000);
  await screen('first-send-pair');
  await type(prompt);
  await until((s) => unplaced(s) && s.draft === prompt.length, 'Keep typed draft unplaced');
  await button('submit');
  // A hardware Enter on a large display follows the submission path.
  // The same key inserts a newline on the phone.
  const portrait = page.viewportSize();
  await page.setViewportSize({ width: 1180, height: 820 });
  await until((s) => unplaced(s) && s.width === 1180, 'Expand to keyboard width');
  await button('composer-text');
  await page.keyboard.press('Enter');
  await desktop.until(
    (s) => s.composition.scratches === 1 && !s.saving && s.chats === count,
    'Only the unsent scratch reaches the host',
    30000,
  );
  await until((s) => unplaced(s) && s.draft === prompt.length, 'No account selected implicitly');
  await page.setViewportSize(portrait);
  await page.reload();
  await until(
    (s) => unplaced(s) && s.draft === prompt.length,
    'Restore the same unplaced prompt and block sending after reload',
    30000,
  );
  await button('location-1');
  await button('project-standalone');
  await until(
    (s) =>
      s.composition.placed &&
      !s.composition.project &&
      !s.controls['missing-location'] &&
      !s.controls.fix &&
      !s.composition.send &&
      s.draft === prompt.length &&
      s.auth === 'pending',
    'Choosing Standalone retains the unselected account',
  );
  await screen('first-send-location');
  const { fleet } = desktop.saved().meta;
  const account = fleet.accounts.find((a) => a.provider === 'codex');
  const connection = fleet.connections.find((c) => c.accountId === account.id);
  await button('location-2');
  await button('agent-' + connection.id);
  await until(
    (s) =>
      s.auth === 'ready' &&
      s.models > 0 &&
      s.composition.send &&
      s.draft === prompt.length &&
      s.chats === count &&
      !s.composition.agentOpen,
    'Use the explicitly chosen account',
  );
  await screen('first-send-ready');
  await button('submit');
  await until(
    (s) => s.messages === 2 && s.outcome === 'complete' && !s.draft && !s.saving,
    'First remote reply',
    30000,
  );
  await desktop.until(
    (s) => s.chats === count + 1 && !s.saving && !s.running && s.composition.scratches === 0,
    'Host saved the remote reply and removed the original scratch',
    30000,
  );
  assert.equal(findReply(desktop.saved, prompt), connection.id);
  await screen('first-send-reply');
  await button('mobile-new');
  const automatic = (s) =>
    s.ready &&
    s.composition?.projectsReady &&
    s.composition.scratch &&
    s.composition.placed &&
    !s.composition.project &&
    !s.controls['missing-location'] &&
    !s.draft &&
    s.auth === 'ready' &&
    s.models > 0 &&
    s.chats === count + 1;
  await until(automatic, 'New conversation selects Standalone');
  await screen('first-send-new');
  await page.reload();
  await until(automatic, 'Restore the recent Standalone choice after reload', 30000);
  await screen('first-send-restored');
  console.log(name, 'first-send passed');
}
