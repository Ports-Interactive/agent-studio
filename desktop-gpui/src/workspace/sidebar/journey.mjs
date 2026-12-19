// Real desktop, paired phone view and isolated app-server. Prompt labels are
// fixture input only. The probe reports enum IDs and geometry, never chat text.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

function status(frame, id, expected) {
  return Object.keys(frame.controls).find((key) =>
    key.startsWith('nav-status/' + id + '/' + expected + '/'),
  );
}
function states(frame, ids) {
  return (
    status(frame, ids.progress, 'compact/timer/2/3') &&
    status(frame, ids.asking, 'none/question/0/0') &&
    status(frame, ids.limited, 'limit/none/0/0') &&
    status(frame, ids.done, 'none/none/0/0')
  );
}
function anchors(frame, ids, mobile) {
  const first = frame.controls['open-' + ids.done];
  const [x, y, w, h] = first;
  const [headerX, headerY, headerWidth] = frame.controls['nav-search'];
  assert(x >= headerX && x + w <= headerX + headerWidth + 1 && y > headerY);
  assert(h >= (mobile ? 44 : 30));
  for (const id of [ids.done, ids.limited]) {
    const [ax, ay, aw, ah] = frame.controls['archive-' + id];
    assert(aw >= (mobile ? 44 : 24) && ah >= (mobile ? 44 : 24));
    assert(ax + aw <= headerX + headerWidth + 1 && ay >= y);
  }
  assert(!frame.controls['archive-' + ids.asking]);
  assert(!frame.controls['archive-' + ids.progress]);
}
function progressOnly(frame, ids) {
  return (
    !frame.navigation.searching &&
    frame.controls['clear-search'] &&
    frame.controls['open-' + ids.progress] &&
    !frame.controls['open-' + ids.done] &&
    !frame.controls['open-' + ids.asking]
  );
}
export async function nativeSidebar({
  press,
  send,
  saved,
  shot,
  state,
  until,
  type,
  input,
  viewers,
}) {
  const ids = {};
  async function chat(key, text, test) {
    await press('nav-add');
    await until((s) => !s.messages && !s.draft, 'Empty conversation before ' + key);
    await send(text);
    await until((s) => !s.saving && test(s), 'Persist ' + key);
    const chat = saved().chats.find((c) => c.messages[0].blocks[0].text === text);
    assert(chat, key + ' absent from saved conversations');
    ids[key] = chat.id;
  }
  await chat('snoozed', 'Reroute later', (s) => s.outcome === 'complete');
  await press('actions-' + ids.snoozed);
  await press('snoozes');
  await until(
    (s) => !s.panel && !s.saving && !s.controls['open-' + ids.snoozed],
    'Snooze the first chat',
  );
  await chat('limited', 'Burn rate [limit]', (s) => s.outcome === 'error');
  await chat('progress', 'Map travel [sidebar-progress]', (s) => s.running === 1);
  await chat('asking', 'Ask team [question]', (s) => s.running === 2 && s.questions === 1);
  await chat('done', 'Write itinerary', (s) => s.outcome === 'complete' && s.running === 2);
  const live = await until(
    (s) => states(s, ids),
    'Expose live progress, compacting, question, limit, complete',
  );
  anchors(live, ids, false);
  await shot('side-live');
  const [x, y, w, h] = live.controls['open-' + ids.progress];
  input('hover', x + w / 2, y + h / 2);
  await shot('side-hover');
  await press('History');
  await until(
    (s) => status(s, ids.snoozed, 'snooze/none/0/0'),
    'Snooze marker in its history session',
  );
  await shot('side-history');
  await press('Active');
  await press('nav-search');
  await type('Map tra');
  await until((s) => progressOnly(s, ids), 'Filter live conversations by the first message');
  await shot('side-search');
  input('enter');
  await until((s) => s.outcome === 'running' && !s.questions, 'Open first search result');
  await press('clear-search');
  await until((s) => !s.controls['clear-search'] && states(s, ids), 'Restore the full live list');
  await press('Active');
  input('end');
  await until((s) => s.navigation.keyboard && s.navigation.focused, 'Focus the last row');
  input('menu');
  await until((s) => s.panel && s.controls.delete, 'Open menu under keyboard selection');
  input('end');
  await shot('side-end');
  input('escape');
  await until((s) => !s.panel && s.navigation.focused, 'Dismiss without deleting');
  assert.equal(saved().chats.length, 5);
  assert(state().navigation.keyboard);
  input('menu');
  await until((s) => s.panel && s.controls.delete, 'Reopen the row menu');
  input('end');
  input('enter');
  await until(
    (s) => s.panel && s.controls.cancel && s.controls.confirm && s.controls['close-panel'],
    'Confirm deletion without changing the conversation',
  );
  await until((s) => s.dialogFocus === 'close', 'Start at the safe Close button');
  input('backtab');
  await until((s) => s.dialogFocus === 'inside', 'Reverse Tab stays inside the dialog');
  input('tab');
  await until((s) => s.dialogFocus === 'close', 'Tab wraps to the first visible action');
  input('tab');
  await until((s) => s.dialogFocus === 'cancel', 'Reach the safe Cancel button');
  input('enter');
  await until((s) => !s.panel && s.navigation.focused, 'Cancel returns to the conversation list');
  assert.equal(saved().chats.length, 5);
  await viewers(ids);
  await press('open-' + ids.asking);
  await press('answer-0');
  await press('submit-answers');
  await until(
    (s) =>
      s.running === 1 &&
      !s.saving &&
      s.outcome === 'complete' &&
      status(s, ids.asking, 'none/none/0/0'),
    'Clear the question marker once answered',
  );
  await press('open-' + ids.progress);
  await until((s) => s.outcome === 'running' && !s.draft, 'Activate the unfinished plan');
  // Stop deliberately waits half a second after replacing another control.
  await pause(620);
  await press('submit');
  await until(
    (s) =>
      !s.running &&
      !s.saving &&
      s.outcome === 'cancelled' &&
      status(s, ids.progress, 'none/none/0/0'),
    'Clear timer, plan, compaction and motion on cancellation',
  );
  await shot('side-stopped');
  console.log('Desktop activity, snooze, search, menu focus, cancellation and answer passed');
}

export async function viewerSidebar({ desktop, page, button, until, screen, state, name }) {
  const ids = desktop.sidebar;
  await button('open-nav');
  const frame = await until((s) => states(s, ids), 'Receive sidebar states');
  anchors(frame, ids, true);
  const instant = (reduce) => 'nav-mark/' + ids.progress + '/Compact/' + (reduce ? '0' : '1');
  const sample = async (reduce) => {
    const mark = instant(reduce);
    const s = await until(
      (s) => s.controls[mark],
      'Render compacting ' + (reduce ? 'without' : 'with') + ' motion',
    );
    const [x, y, width, height] = s.controls[mark];
    assert(width >= 14 && height >= 14);
    const clip = { x, y, width, height };
    const png = await page.screenshot({ clip, scale: 'device' });
    // Compare decoded RGBA at native resolution, independent of the PNG encoder.
    const pixels = await page.evaluate(async (data) => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + data;
      await image.decode();
      const node = document.createElement('canvas');
      node.width = image.width;
      node.height = image.height;
      const ctx = node.getContext('2d');
      ctx.drawImage(image, 0, 0);
      return Array.from(ctx.getImageData(0, 0, image.width, image.height).data);
    }, png.toString('base64'));
    assert(new Set(pixels).size > 8, 'Compacting mark was blank');
    const end = (await state()).controls[mark];
    return {
      bounds: s.controls[mark],
      stable: end && s.controls[mark].every((v, i) => v === end[i]),
      pixels: Buffer.from(pixels),
    };
  };
  const moved = async (reduce, delay) => {
    // A change from 59s to 1m 0s legitimately moves this icon. Compare
    // identical footprints so a clock tick cannot mimic a live animation.
    const deadline = Date.now() + 6000;
    while (Date.now() < deadline) {
      const a = await sample(reduce);
      await pause(delay);
      const b = await sample(reduce);
      if (a.stable && b.stable && a.bounds.every((v, i) => b.bounds[i] === v)) {
        return !a.pixels.equals(b.pixels);
      }
    }
    throw Error('No stationary layout for the live mark');
  };
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await screen('side-live');
  let changed = false;
  for (const delay of [210, 280, 330, 430]) {
    if (await moved(false, delay)) {
      changed = true;
      break;
    }
  }
  assert(changed, 'Compaction never moved while motion was enabled');
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await until((s) => s.controls[instant(true)], 'Observe reduced-motion change');
  await screen('side-reduced');
  assert(!(await moved(true, 380)), 'Compaction moved under reduced motion');
  await button('History');
  await until((s) => status(s, ids.snoozed, 'snooze/none/0/0'), 'Viewer history keeps snooze');
  await screen('side-history');
  await button('Active');
  await button('nav-search');
  await page.keyboard.insertText('Map tra');
  await until((s) => progressOnly(s, ids), 'Search using the mobile input bridge');
  await screen('side-search');
  await button('clear-search');
  await until((s) => !s.controls['clear-search'] && states(s, ids), 'Clear viewer search');
  await button('open-' + ids.asking);
  await until((s) => !s.drawer && s.questions === 1, 'Open pending question');
  await screen('side-asking');
  console.log(name, 'paired sidebar marks, motion, snooze, mobile filters and open passed');
}
