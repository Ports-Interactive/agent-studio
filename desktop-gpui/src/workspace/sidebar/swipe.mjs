// Invoked by workspace-native.mjs --drawer on its paired, disposable relay.
// The fixture authors only the isolated workspace belonging to this run.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';
import { seedReading } from '../../scroll/journey.mjs';
import { largeWorkspace } from '../../../../tests/large-workspace.ts';

export async function seedDrawer(service, profile) {
  const { latest, daily, send } = await seedReading(service);
  const peer = testDevice(service);
  const { revision } = await peer.call('v1/state/revision');
  const { meta } = await peer.call('v1/state/meta');
  const at = new Date().toISOString();
  meta.comparisons = [
    {
      id: randomUUID(),
      at,
      createdAt: at,
      isolation: 'standalone',
      runs: [latest, daily].map((c) => ({ conversationId: c.id })),
    },
  ];
  // Match the visual reference's message bodies while retaining an actual
  // live connection to the disposable host for this viewer.
  const chat = largeWorkspace().conversations.find((c) => c.title === 'Long performance chat');
  assert(chat && chat.messages.length === 34);
  chat.id = randomUUID();
  chat.archived = false;
  const linked = meta.fleet.connections.find((c) => c.id === send.settings.connectionId);
  const env = meta.fleet.environments.find((e) => e.id === linked.environmentId);
  const path = join(profile, 'home', 'studio');
  mkdirSync(path, { recursive: true });
  chat.location = { computerId: env.computerId, environmentId: env.id, path };
  chat.updatedAt = at;
  chat.settings = send.settings;
  for (const m of chat.messages) if (m.settings) m.settings = send.settings;
  const result = await peer.call('v1/state/patch', { revision, meta, upsert: [chat] });
  assert(!result.conflict);
  // Keep all widths on a common paired workspace. Only tear a Viewer down
  // once its synthetic draft and the later clear have reached that workspace.
  const expectDraft = async (text) => {
    const until = Date.now() + 18_000;
    while (Date.now() < until) {
      const { drafts } = await peer.call('v1/drafts/read', { since: 0 });
      const row = drafts.find((d) => d.key === 'chat:' + chat.id);
      if (text ? row?.text === text : row?.cleared === true) return;
      await pause(90);
    }
    assert.fail(text ? 'Persist the rotated draft' : 'Persist the rotated draft removal');
  };
  return { chat: chat.id, comparison: latest.id, expectDraft };
}

// Chromium receives complete touch sequences via CDP. The Windows WebKit
// driver provides taps only. Route its synthetic PointerEvents to the GPUI
// canvas and keep that distinction explicit in the evidence.
async function fingers(page, name) {
  const cdp = name === 'chromium' && (await page.context().newCDPSession(page));
  const points = new Map();
  const touch = async (event, x, y, id = 1) => {
    const ending = event === 'cancel' || event === 'up' || event === 'lost';
    const point = ending ? points.get(id) : { x, y, id };
    if (ending) points.delete(id);
    else points.set(id, point);
    if (cdp) {
      const type = { down: 'touchStart', move: 'touchMove', cancel: 'touchCancel', up: 'touchEnd' }[
        event
      ];
      if (event === 'cancel') points.clear();
      await cdp.send('Input.dispatchTouchEvent', { type, touchPoints: [...points.values()] });
    } else {
      await page.evaluate(
        ({ event, point }) => {
          document.querySelector('canvas').dispatchEvent(
            new PointerEvent(event === 'lost' ? 'lostpointercapture' : 'pointer' + event, {
              bubbles: true,
              cancelable: true,
              pointerType: 'touch',
              pointerId: point.id,
              isPrimary: point.id === 1,
              view: window,
              clientX: point.x,
              clientY: point.y,
              button: event === 'move' ? -1 : 0,
              buttons: event === 'up' || event === 'cancel' || event === 'lost' ? 0 : 1,
            }),
          );
        },
        { event, point },
      );
    }
  };
  const drag = async ([x, y], [a, b], n = 6) => {
    await touch('down', x, y);
    for (let i = 1; i <= n; i++) {
      await touch('move', x + ((a - x) * i) / n, y + ((b - y) * i) / n);
      if (!cdp) await pause(16);
    }
  };
  return { drag, touch };
}

// A finger holding still at release must leave a clamped column at the edge.
// Both engines run this extra synthetic path. Chromium's own predictions on
// the CDP path depend on event coalescing and cannot reproduce this on demand.
async function predictedEdge(page, y, from, to) {
  await page.evaluate(
    ({ y, from, to }) => {
      const sign = Math.sign(to - from);
      const canvas = document.querySelector('canvas');
      const event = (kind, x) =>
        new PointerEvent(kind, {
          bubbles: true,
          cancelable: true,
          pointerType: 'touch',
          pointerId: 271,
          isPrimary: true,
          view: window,
          clientX: x,
          clientY: y,
          button: kind === 'pointermove' ? -1 : 0,
          buttons: 1,
        });
      canvas.dispatchEvent(event('pointerdown', from));
      for (let i = 1; i <= 5; i++) {
        const x = from + ((to - from) * i) / 5;
        const move = event('pointermove', x);
        // Model a browser predicting 27 CSS pixels ahead, 10ms into the future.
        const estimate = event('pointermove', x + sign * 27);
        Object.defineProperty(estimate, 'timeStamp', { value: move.timeStamp + 10 });
        Object.defineProperty(move, 'getPredictedEvents', { value: () => [estimate] });
        canvas.dispatchEvent(move);
      }
    },
    { y, from, to },
  );
  await pause(220);
  await page.evaluate(
    ({ y, to }) => {
      document.querySelector('canvas').dispatchEvent(
        new PointerEvent('pointerup', {
          bubbles: true,
          cancelable: true,
          pointerType: 'touch',
          pointerId: 271,
          isPrimary: true,
          view: window,
          clientX: to,
          clientY: y,
          button: 0,
          buttons: 0,
        }),
      );
    },
    { y, to },
  );
  await pause(160);
}

function composerGeometry(s, phone) {
  geometry(s, ['plan-mode', 'attach-image', 'templates', 'model', 'effort', 'submit']);
  const [x, y, width, height] = s.controls.model;
  const art = s.controls['model-art'];
  assert(art, 'Versioned fixture has a model print');
  const [left, top, w, h] = art;
  assert(
    left >= x - 1 && left + w <= x + width + 1 && top >= y - 1 && top + h <= y + height + 1,
    'Keep the print and version inside Model ' + JSON.stringify({ art, model: s.controls.model }),
  );
  if (!phone) return;
  assert(w >= 56 && h >= 31 && height === 44, 'Preserve the full compact print and version');
  const [effort, , level] = s.controls.effort;
  assert(
    effort - left - w >= 1 && level >= 32 && level <= 36.5,
    'Reasoning has its own touch target beside the badge',
  );
  assert(
    Math.abs(y - s.controls.templates[1]) <= 1,
    'Keep the three tools and a versioned model on one line',
  );
  console.log(
    'Phone editor',
    s.width,
    JSON.stringify({ art, model: s.controls.model, effort: s.controls.effort }),
  );
}

function geometry(s, keys) {
  const boxes = [];
  for (const key of keys) {
    assert(s.controls[key], 'Visible ' + key);
    const [x, y, w, h] = s.controls[key];
    assert(
      x >= 0 && y >= 0 && w >= 18 && h >= 24 && x + w <= s.width + 1 && y + h <= s.height + 1,
      key + ' clipped at ' + s.width + ': ' + [x, y, w, h],
    );
    for (const [other, a, b, c, d] of boxes) {
      assert(
        a + c <= x + 1 || x + w <= a + 1 || b + d <= y + 1 || y + h <= b + 1,
        key + ' overlaps ' + other,
      );
    }
    boxes.push([key, x, y, w, h]);
  }
}

export async function drawer({
  width,
  chat,
  comparison,
  expectDraft,
  page,
  name,
  until,
  button,
  state,
  shot,
}) {
  const mobile = width <= 650;
  const span = Math.min(width - 44, 320);
  const { drag, touch } = await fingers(page, name);
  const at = (s) => s.navigation.drawer;
  const rest = (open, extra = () => true) =>
    until(
      (s) =>
        s.drawer === open && at(s).phase === 'rest' && at(s).progress === Number(open) && extra(s),
      'Restore drawer ' + (open ? 'open' : 'closed') + ' at ' + width + ' (' + extra + ')',
      5500,
    );
  const release = () => touch('up');
  const wait = (key) => until((s) => s.controls[key], 'Show ' + key, 6000);
  const escape = async (key) => {
    await page.keyboard.press('Escape');
    await until((s) => !s.controls[key], 'Dismiss ' + key, 5500);
  };
  const panel = async () => {
    const s = await wait('open-' + chat);
    geometry(s, [
      'home',
      'nav-search',
      'Active',
      'History',
      'Screens',
      'account-usage',
      'connections',
      'settings',
      'install',
    ]);
    for (const key of ['account-usage', 'connections', 'settings', 'install']) {
      const [x, , w] = s.controls[key];
      assert(x + w <= (mobile ? span : s.sidebarWidth), key + ' outside the sidebar');
    }
    const history = s.controls.History;
    assert(history[2] >= 62, 'Room for the History label and its count at ' + width);
    await shot('sidebar');
    return s;
  };
  const landscape = async () => {
    const original = page.viewportSize();
    await page.setViewportSize({ width: 844, height: 390 });
    const down = await until(
      (s) =>
        s.width === 844 &&
        s.height === 390 &&
        s.composition.project &&
        s.controls.expand &&
        s.reader.height >= 145,
      'Short landscape keeps a readable transcript and rests the composer',
    );
    assert(!at(down).compact && !down.drawer, 'Sidebar remains pinned in landscape');
    geometry(down, [
      'location-0',
      'location-1',
      'location-2',
      'conversation-actions',
      'expand',
      'submit',
    ]);
    assert(down.controls['location-1'][2] >= 105, 'Full studio folder title');
    assert(down.controls['location-1-full'], 'Selected font and folder label fit');
    const row = down.controls['open-' + chat];
    const usage = down.controls['account-usage'];
    assert(
      row && usage && row[1] + row[3] <= usage[1] && row[3] >= 43,
      'Keep the selected conversation completely visible above the footer',
    );
    const [, top, , height] = down.reader.bounds;
    assert(
      down.reader.runs.some(
        ([i, , y, , h]) => i === 33 && Math.min(y + h, top + height) - Math.max(y, top) >= 12,
      ),
      'Reply prose is visible',
    );

    assert.equal(down.controls['conversation-actions'][2], 44);
    console.log(
      name,
      'landscape',
      JSON.stringify({
        visible: down.reader.height,
        folder: down.controls['location-1'],
        composer: down.controls.expand,
      }),
    );
    await shot('landscape');
    await button('expand');
    const up = await until(
      (s) => s.controls['composer-text'] && s.controls['plan-mode'],
      'Touch to expand',
    );
    composerGeometry(up, true);
    assert(up.reader.height >= 95, 'Expanded one-line editor leaves conversation space');
    assert.equal(up.controls['submit'][3], 44);
    await shot('landscape-editor');
    await page.keyboard.insertText('Rotate');
    await page.keyboard.press('Enter');
    await page.keyboard.insertText('draft');
    await until((s) => s.draft === 12 && s.messages === 34, 'Phone Enter inserts a newline');
    await page.touchscreen.tap(325, 20);
    const resting = await wait('expand');
    assert.equal(resting.draft, 12);
    await expectDraft('Rotate\ndraft');
    await page.setViewportSize(original);
    const back = await until(
      (s) =>
        s.width === original.width &&
        s.height === original.height &&
        s.controls['composer-text'] &&
        !s.controls.expand,
      'Restore tall pinned viewport',
    );
    assert.equal(back.draft, 12, 'Keep the landscape draft across rotation');
    await button('composer-text');
    await page.keyboard.press('Control+a');
    await until(
      (s) => s.composition.caret[0] === 0 && s.composition.caret[1] === 12 && s.draft === 12,
      'Select both lines after rotation',
    );
    await page.keyboard.press('Backspace');
    await until((s) => !s.draft && s.messages === 34, 'Clear the isolated draft');
    await expectDraft('');
    const { draftEdits } = await import('../../composition/ime.mjs');
    await draftEdits({ page, name, until, expectDraft, shot });
  };
  const checkChat = async () => {
    const s = await until(
      (s) => !s.drawer && s.messages === 34 && s.controls.submit,
      'Open the chat',
    );
    assert.equal(s.draft, 0, 'Each new Viewer starts with an empty saved draft');
    const frame = s.controls['chat-card'];
    assert(frame, 'Measured chat frame');
    const inset = width - frame[0] - frame[2];
    if (width < 761)
      assert(inset <= 1 && frame[1] === (mobile ? 48 : 44), 'Full-width chat ' + frame);
    else assert(inset >= 12 && inset <= 14 && frame[1] >= 44, 'Inset chat ' + frame);
    if (width >= 761)
      assert(Math.abs(frame[0] - s.sidebarWidth - inset) <= 1, 'Balanced card margins');
    const center = frame[0] + frame[2] / 2;
    const [left, , editor] = s.controls['usage-strip'];
    assert(
      Math.abs(left + editor / 2 - center) <= 2,
      'Centered editor ' + JSON.stringify({ left, editor, center }),
    );
    console.log(
      name,
      width,
      'portrait',
      JSON.stringify({
        frame,
        side: s.sidebarWidth,
        editor: [left, editor],
        locations: [0, 1, 2].map((i) => s.controls['location-' + i]),
      }),
    );
    const inline = width > 650 && width < 761;
    const actions = inline
      ? [
          'chat-history',
          'chat-snooze',
          'chat-pin',
          'chat-fork',
          'chat-time',
          'go-first',
          'model-context',
          'chat-settings',
        ]
      : ['conversation-actions'];
    geometry(s, ['location-0', 'location-1', 'location-2', ...actions, 'submit']);
    assert.equal(!!s.controls['conversation-actions'], !inline);
    if (width === 651) {
      assert(s.controls['location-1'][2] >= 42, 'Folder icon and disclosure fit');
    } else {
      assert(s.controls['location-1-full'], 'Folder title and disclosure fit at ' + width);
    }
    await shot('chat');
    if (s.controls.expand) await button('expand');
    const expanded = await wait('plan-mode');
    composerGeometry(expanded, mobile);
    await shot('editor');
    if (inline) {
      await button('chat-settings');
      await until((s) => s.panel, 'Open inline chat instructions');
      await shot('inline');
      await page.keyboard.press('Escape');
      await until((s) => !s.panel, 'Close inline chat instructions');
      return;
    }
    await button('conversation-actions');
    const menu = await wait('chat-settings');
    geometry(menu, ['conversation-actions', 'chat-settings']);
    await shot('menu');
    await drag([6, 520], [250, 520]);
    await pause(200);
    await release();
    await pause(280);
    await rest(false, (s) => s.controls['chat-settings']);
    await escape('chat-settings');
  };
  const ready = await until(
    (s) => s.ready && s.navigation?.drawer && s.controls['location-0'],
    'Authenticated drawer',
  );
  assert.equal(ready.width, width);
  assert.equal(at(ready).compact, mobile);
  await shot('welcome');
  if (!mobile) {
    assert(!ready.controls['open-nav'] && !ready.controls['close-nav']);
    await panel();
    await button('open-' + chat);
    await checkChat();
    await drag([6, 520], [250, 520]);
    await release();
    const pinned = await rest(false, (s) => s.controls['open-' + chat]);
    assert(!pinned.controls['phone-nav']);
    if (width === 761) await landscape();
    else {
      // A pinned sidebar ignores a sideways edge fling. The editor and
      // toolbar outside it must still receive the very next tap.
      await button('chat-settings');
      await until((s) => s.panel, 'First tap outside the pinned sidebar');
      await page.keyboard.press('Escape');
      await until((s) => !s.panel, 'Return to the inline actions');
    }
    console.log(name, width, 'fixed sidebar and toolbar geometry passed');
    return;
  }

  geometry(ready, ['open-nav', 'mobile-new']);
  assert.equal(ready.controls['open-nav'][2], 44);
  assert(!ready.controls['drawer-backdrop']);
  if (!ready.composition.scratch) {
    await button('mobile-new');
    await until((s) => s.composition.scratch && !s.messages, 'Fresh chat');
  }
  await button('location-2');
  await until((s) => s.composition.agentOpen, 'Agent menu');
  await drag([6, 520], [250, 520]);
  await pause(200);
  await release();
  await pause(280);
  await rest(false, (s) => s.composition.agentOpen);
  await page.keyboard.press('Escape');
  await until((s) => !s.composition.agentOpen, 'Dismiss agent');
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await until((s) => s.reader.motion, 'Enable transitions');
  const follow = async (px) => {
    const s = await until(
      (s) =>
        at(s).phase === 'tracking' &&
        s.controls['phone-nav'] &&
        Math.abs(s.controls['phone-nav'][0] - px) < 3,
      'Follow the finger to ' + px,
      5000,
    );
    assert(s.controls['drawer-backdrop']);
    assert.equal(s.controls['phone-nav'][2], span);
    assert.equal(s.controls['phone-nav'][3], 844);
    return s;
  };
  const record = () =>
    page.evaluate(() => {
      window.drawerFrames = [];
      window.monitorDrawer = true;
      function sample() {
        const d = window.studioFrame.navigation.drawer;
        window.drawerFrames.push({ phase: d.phase, progress: d.progress });
        if (window.monitorDrawer) requestAnimationFrame(sample);
      }
      requestAnimationFrame(sample);
    });
  const stop = () =>
    page.evaluate(() => {
      window.monitorDrawer = false;
      return window.drawerFrames;
    });
  const nudges = async () => {
    await record();
    await drag([6, 520], [22, 300]);
    await release();
    await rest(false);
    await drag([200, 520], [340, 520]);
    await release();
    await rest(false);
    await pause(200);
    const ignored = await stop();
    assert(
      ignored.length && ignored.every((f) => f.phase === 'rest' && f.progress === 0),
      'Vertical and interior drags belong to the page',
    );
    await drag([6, 520], [60, 520]);
    await follow(-266);
    await pause(250);
    await release();
    const short = await rest(false);
    assert(!short.controls['drawer-backdrop']);

    await drag([6, 520], [250, 520]);
    await follow(244 - span);
    await touch('cancel');
    await rest(false);

    // A browser may lose capture before either up or pointercancel.
    // Synthesize that sequence on both engines and reuse the pointer ID.
    // Keeping the old drawer claim would swallow the fresh tap.
    const synthetic = await fingers(page, 'synthetic');
    await synthetic.drag([6, 520], [250, 520]);
    await follow(244 - span);
    await synthetic.touch('lost');
    const reset = await rest(false);
    const [tx, ty, tw, th] = reset.controls['open-nav'];
    await synthetic.touch('down', tx + tw / 2, ty + th / 2);
    await synthetic.touch('up');
    await rest(true, (s) => at(s).focus === 'close');
    await button('close-nav');
    await rest(false, (s) => at(s).focus === 'toggle');

    await drag([6, 520], [250, 520]);
    await follow(244 - span);
    await touch('down', 248, 451, 2);
    await rest(false);
    if (name === 'chromium') await touch('cancel');
    else {
      await touch('up', 0, 0, 2);
      await release();
    }
    await rest(false);
  };
  if (width === 390) await nudges();
  await drag([6, 520], [250, 520]);
  await follow(244 - span);
  await shot('partial');
  await record();
  await release();
  const opened = await rest(true, (s) => at(s).focus === 'close');
  const settled = await stop();
  assert(
    settled.some((f) => f.phase === 'settling' && f.progress > 244 / span && f.progress < 1),
    'Released drawer should ease the remaining distance ' + JSON.stringify(settled),
  );
  assert.equal(opened.controls['close-nav'][2], 44);
  await panel();
  await wait('nav-trapped');
  for (const key of ['Shift+Tab', 'Shift+Tab', 'Tab', 'Tab']) {
    await page.keyboard.press(key);
    await pause(100);
    assert((await state()).controls['nav-trapped'], key + ' left the drawer');
  }
  await drag([250, 520], [40, 520]);
  await follow(-210);
  await release();
  const back = await rest(false, (s) => at(s).focus === 'toggle');
  assert(!back.controls['drawer-backdrop']);
  // The drawer had real browser focus via Tab. Closing by touch removes
  // the focused semantic node. Hardware keys must still reach GPUI.
  assert(
    await page.evaluate(() => document.activeElement?.tagName === 'TEXTAREA'),
    'A pan following keyboard traversal restores the GPUI key receiver',
  );
  // Tap as soon as the drawer has slid shut. No inertia from the pan
  // should remain to catch that first tap instead of opening the drawer.
  await button('open-nav');
  await rest(true, (s) => at(s).focus === 'close');
  await page.keyboard.press('Escape');
  await rest(false, (s) => at(s).focus === 'toggle');
  if (width === 390) {
    for (let i = 0; i < 2; i++) {
      await page.keyboard.press('Control+b');
      await rest(true, (s) => at(s).focus === 'close');
      await page.keyboard.press('Escape');
      await rest(false, (s) => at(s).focus === 'toggle');
    }
    await button('open-nav');
    await rest(true, (s) => at(s).focus === 'close');
    // Release within the last movement's velocity window. Waiting for a
    // screenshot or probe before lifting the finger would mask a stale fling.
    await drag([280, 485], [16, 485], 6);
    await release();
    await rest(false, (s) => at(s).focus === 'toggle');
  }
  await button('open-nav');
  await button('open-' + chat);
  await checkChat();
  if (width === 390) {
    await wait('expand');
    await button('expand');
    await wait('composer-text');
    await button('effort');
    await wait('effort-track');
    await drag([6, 520], [250, 520]);
    await pause(200);
    await release();
    await pause(280);
    await rest(false, (s) => s.panel && s.controls['effort-track']);
    await escape('effort-track');
    await pause(260);
    const start = await until(
      (s) => s.reader?.height > 0 && s.feed.max > 500,
      'Scrollable conversation',
    );
    // The content starts at the bottom. A vertical gesture launched from the
    // edge must reveal earlier messages and leave the drawer hidden.
    await drag([6, 244], [19, 523]);
    await pause(150);
    await release();
    await until(
      (s) => s.feed.position < start.feed.position - 120 && !s.drawer,
      'Vertical drag reached the chat',
    );

    await page.emulateMedia({ reducedMotion: 'reduce' });
    await until((s) => !s.reader.motion, 'Reduced motion preference');
    await drag([6, 520], [250, 520]);
    await follow(244 - span);
    await record();
    await release();
    await rest(true, (s) => at(s).focus === 'close');
    const reduced = await stop();
    assert(!reduced.some((f) => f.phase === 'settling'));
    await shot('reduced');
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await until((s) => s.reader.motion, 'Restore motion preference');
    await button('open-' + comparison);
    const grid = await until(
      (s) => s.comparison === 2 && s.controls['repo-grid'] && s.repos.maxX > 100,
      'Scrollable comparison',
    );
    const [left, top, , height] = grid.controls['repo-grid'];
    const edge = Math.max(6, Math.ceil(left) + 4);
    assert(edge <= 28, 'Grid overlaps navigation edge');
    const y = Math.round(top + height / 2);
    await drag([315, y], [30, y]);
    await pause(220);
    await release();
    // Return halfway from the edge, then exhaust the remaining horizontal
    // travel from the interior. Neither gesture should open the drawer.
    await pause(160);
    const right = await until((s) => s.repos.x < -180, 'Pan toward the second run');
    await drag([edge, y], [edge + 125, y]);
    await pause(220);
    assert.equal(at(await state()).phase, 'rest', 'Scrollable content owns the first pan');
    await release();
    await pause(160);
    await until(
      (s) => s.repos.x > right.repos.x + 50 && s.repos.x < -10 && !s.drawer,
      'Return toward the leading column',
    );
    await drag([46, y], [364, y]);
    await pause(220);
    await release();
    await pause(160);
    await until((s) => s.repos.x >= -1 && !s.drawer, 'Horizontal scroll exhausted');
    await shot('comparison');
    for (const [from, to, end] of [
      [372, 8, -grid.repos.maxX],
      [36, 384, 0],
    ]) {
      await predictedEdge(page, y, from, to);
      const still = await state();
      // ScrollHandle.offset() may still report the pending unclamped delta
      // from render. Verify both actual post-layout column positions.
      for (const id of ['repo-column-0', 'repo-column-1']) {
        const x = still.controls[id][0] - grid.controls[id][0];
        assert(
          !still.drawer && Math.abs(x - end) <= 1,
          'Stationary finger-up preserves the horizontal edge ' + JSON.stringify({ id, end, x }),
        );
      }
    }
    await drag([edge, y], [edge + 244, y]);
    await follow(244 - span);
    await release();
    await rest(true, (s) => at(s).focus === 'close');
    await page.touchscreen.tap(365, 390);
    await rest(false, (s) => at(s).focus === 'toggle');
    await button('open-nav');
    await button('close-nav');
    await rest(false, (s) => at(s).focus === 'toggle');
    await button('open-nav');
    await button('open-' + chat);
    await until(
      (s) => !s.drawer && s.messages === 34 && s.controls.submit,
      'Return to the saved chat',
    );
    const { mobileViewport } = await import('./viewport.mjs');
    await mobileViewport({ name, page, until, button, shot, drag, release, rest, expectDraft });
  }
  console.log(
    name,
    width,
    name === 'chromium' ? 'CDP touch' : 'synthetic pointer',
    'drawer gestures, transition, keyboard, menus and geometry passed',
  );
}
