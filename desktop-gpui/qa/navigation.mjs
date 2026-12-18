import assert from 'node:assert/strict';

const y = (s, id) => s.controls['open-' + id]?.[1];
const listed = (s, ids) =>
  ids.every((id, i) => y(s, id) > 0 && (!i || y(s, id) > y(s, ids[i - 1])));
const order = (s, ids) => listed(s, ids) && !s.saving && !s.panel;
const ranked = (saved) =>
  [...saved().meta.sidebarOrder.chats].sort((a, b) => (a.rank < b.rank ? -1 : 1)).map((e) => e.id);

export async function nativeNavigation({ send, press, until, input, shot, saved, state }) {
  const ids = [];
  for (const name of ['Apricot', 'Blueberry', 'Cherry']) {
    if (ids.length) {
      await press('nav-add');
      await until((s) => !s.messages && s.provider === 'codex', 'Fresh draft');
    }
    await send(name);
    await until(
      (s) => !s.saving && s.messages === 2 && !s.running && s.outcome === 'complete',
      'Complete ' + name,
    );
    ids.push(saved().chats.find((c) => c.messages[0].blocks[0].text === name).id);
  }
  const [a, b, c] = ids;
  await until((s) => order(s, [c, b, a]), 'Most recent first');
  await shot('default');
  await press('Active');
  await until((s) => s.navigation.focused, 'Focus list');
  input('end');
  await until(
    (s) => s.navigation.keyboard && s.navigation.index === 4,
    'End follows the last chat',
  );
  input('altup');
  await until((s) => order(s, [c, a, b]) && s.navigation.index === 3, 'Alt+Up moves one chat');
  assert.deepEqual(ranked(saved), [c, a, b]);
  input('menu');
  await until((s) => s.panel && s.controls['move-up'] && s.controls['move-down'], 'Shift+F10 menu');
  await shot('context');
  await press('move-up');
  await until((s) => order(s, [a, c, b]) && s.navigation.index === 2, 'Move from the menu');
  assert.deepEqual(ranked(saved), [a, c, b]);
  const frame = state();
  const [x, top, width, h] = frame.controls['open-' + b];
  input('drag', x + width / 2, top + h / 2, Math.round((y(frame, a) - top - h / 4) * frame.scale));
  await until((s) => order(s, [b, a, c]), 'Drag across adjacent rows');
  assert.deepEqual(ranked(saved), [b, a, c]);
  await press('actions-' + c);
  await press('pins');
  await until(
    (s) => order(s, [c, b, a]) && s.controls['group-pinned-false'],
    'Pin chat outside its group',
  );
  assert.equal(saved().meta.pins[0].conversationId, c);
  const folder = Object.keys(state().controls).find(
    (k) => k.startsWith('group-section-') && k.includes('/'),
  );
  assert(folder);
  await press(folder);
  await until((s) => y(s, c) > 0 && !y(s, a) && !y(s, b), 'Collapse folder, retain pin');
  await press(folder);
  await until((s) => order(s, [c, b, a]), 'Expand folder');
  await shot('pinned');
  console.log('GPUI keyboard, context menu, mouse drag, pin and folder collapse passed');
  return ids;
}
export async function viewerNavigation({ desktop, page, button, until, screen, name }) {
  const [a, b, c] = desktop.navigation;
  const [first, last] = ranked(desktop.saved).filter((id) => id !== c);
  assert.deepEqual(new Set([first, last]), new Set([a, b]));
  await button('open-nav');
  const state = await until((s) => order(s, [c, first, last]), 'Receive pin and placements');
  await screen('pinned');
  const [x, t, width, h] = state.controls['open-' + last];
  if (name === 'chromium') {
    const session = await page.context().newCDPSession(page);
    const finger = (type, points) =>
      session.send('Input.dispatchTouchEvent', { type, touchPoints: points });
    await finger('touchStart', [{ x: x + width / 2, y: t + h / 2 }]);
    await until((s) => s.panel && !!s.controls['move-up'], 'Hold for context menu', 5000);
    await finger('touchEnd', []);
    await screen('context');
    await button('move-up');
  } else {
    const yFirst = y(state, first);
    await page.mouse.move(x + width / 2, t + h / 2);
    await page.mouse.down();
    await page.mouse.move(x + width / 2, yFirst + h / 4, { steps: 10 });
    await page.mouse.up();
  }
  await until((s) => order(s, [c, last, first]), 'Reorder viewer rows');
  await desktop.until((s) => order(s, [c, last, first]), 'Desktop sees viewer ordering');
  const places = ranked(desktop.saved);
  assert(places.indexOf(last) < places.indexOf(first));
  await screen('moved');
  console.log(name, 'remote pin, ordering and sync back to desktop passed');
}
