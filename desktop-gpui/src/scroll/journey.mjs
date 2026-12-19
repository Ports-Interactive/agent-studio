// Run only from workspace-native.mjs on its private desktop and loopback
// relay. All authoring here belongs to a synthetic second computer.
import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { setTimeout as pause } from 'node:timers/promises';
import { testDevice } from '../../relay-client/tests/fixture.mjs';
import { largeWorkspace } from '../../../tests/large-workspace.ts';

// A layout event doesn't guarantee presentation. A rotation must yield a
// visible compositor frame before the following tap changes the page again.
async function presentation(page, shot, name) {
  try {
    await shot(name);
  } catch (error) {
    if (!page) throw error;
    const status = await page.evaluate(() => {
      const canvas = document.querySelector('canvas');
      if (!canvas) return { canvas: false };
      const rect = canvas.getBoundingClientRect();
      const gl = canvas.getContext('webgl2');
      return {
        width: innerWidth,
        height: innerHeight,
        dpr: devicePixelRatio,
        box: [rect.x, rect.y, rect.width, rect.height],
        backing: [canvas.width, canvas.height],
        bitmapRenderer: !gl && !!canvas.getContext('bitmaprenderer'),
        context: gl
          ? {
              lost: gl.isContextLost(),
              size: [gl.drawingBufferWidth, gl.drawingBufferHeight],
              preserved: gl.getContextAttributes()?.preserveDrawingBuffer,
            }
          : null,
        events: window.readingEvents,
      };
    });
    console.log('Canvas presentation', name, JSON.stringify(status));
    throw error;
  }
}

export async function seedReading(relay) {
  const peer = testDevice(relay);
  const deadline = Date.now() + 18_000;
  let connection;
  do {
    if ((await peer.call('v1/state/revision')).revision > 0) {
      const { meta } = await peer.call('v1/state/meta');
      const codex = meta?.fleet?.accounts?.find((a) => a.provider === 'codex');
      connection = meta?.fleet?.connections?.find((c) => c.accountId === codex?.id);
      if (connection) break;
    }
    await pause(120);
  } while (Date.now() < deadline);
  assert(connection, 'Wait for the isolated app-server');
  assert.equal(Object.keys((await peer.call('v1/state/manifest')).chats).length, 0);
  async function publish(...upsert) {
    const { revision } = await peer.call('v1/state/revision');
    const patch = await peer.call('v1/state/patch', { revision, upsert });
    assert(!patch.conflict, 'Another writer edited the fixture');
  }
  const at = (age = 0) => new Date(Date.now() - age * 3_600_000).toISOString();
  const settings = {
    connectionId: connection.id,
    provider: 'codex',
    model: 'gpt-5.5',
    reasoning: 'high',
    instructions: '',
  };
  const row = (role, text, age) => ({
    id: randomUUID(),
    role,
    createdAt: at(age),
    status: 'complete',
    ...(role === 'assistant' && { runId: randomUUID(), settings }),
    blocks: [{ type: 'markdown', text }],
  });
  const pair = (number, age, body = 'The sampling station was quiet.') => [
    row('user', 'Check the measurements for station ' + number + '.', age),
    row('assistant', 'Station ' + number + '. ' + body, age),
  ];
  const chat = (title, messages) => ({
    id: randomUUID(),
    title,
    titleStatus: 'generated',
    createdAt: messages[0].createdAt,
    updatedAt: messages.at(-1).createdAt,
    messages,
    settings,
    archived: false,
  });
  const latest = chat('Short reply', pair('Lake', 0));
  const daily = chat('Day markers', [
    ...pair('Nine', 73),
    ...pair('River', 36),
    ...pair('West', 0),
  ]);
  const items = Array.from({ length: 997 }, (_, n) => pair(n + 1, 50 - (n / 997) * 48)).flat();
  const long = chat('Station reports', items);
  const detailed = largeWorkspace().conversations[0].messages[1];
  // Preserve every activity and tool. Short prose keeps the lower Collapse
  // control on screen even in the narrow portrait layout.
  detailed.blocks.at(-1).text = 'All stations accounted for.';
  const end = [row('user', 'Read the last shift.', 0), { ...detailed, settings, createdAt: at() }];
  const work = chat('Shift log', [
    ...items.slice(0, 32).map((m) => ({ ...m, id: randomUUID() })),
    ...end,
  ]);
  const send = chat(
    'Forecast',
    Array.from({ length: 20 }, (_, i) => pair('Forecast ' + i, 0)).flat(),
  );
  const code = chat('Crossing tracks', [
    row('user', 'Read the line.', 0),
    row(
      'assistant',
      'A **São Paulo** stop.\n\n![hidden-image](hidden-image)\n\n~~~js\nconst train = 17;\n~~~\n\nLate departure.',
      0,
    ),
    row('assistant', 'Continue into the next section.', 0),
    row('user', 'Change from Platform 2.', 0),
    row('user', 'Two stops left.', 0),
    ...Array.from({ length: 6 }, (_, i) => pair('Local ' + i, 0)).flat(),
  ]);
  // A genuine referenced image beside the first selectable line. All bytes
  // and identifiers belong to this disposable, loopback-only test relay.
  const image = await readFile(new URL('../../../static/icons/icon-192.png', import.meta.url));
  const hash = createHash('sha256').update(image).digest('hex');
  const origin = new URL(relay.origin);
  assert.equal(origin.hostname, '127.0.0.1');
  assert.equal(origin.protocol, 'http:');
  const uploaded = await fetch(new URL('/v1/images/' + hash, origin), {
    method: 'PUT',
    body: image,
    redirect: 'error',
    headers: {
      authorization: 'Bearer ' + relay.key,
      'content-type': 'image/png',
      'x-environment-id': peer.environment,
      'x-studio-images': '1',
    },
  });
  assert.equal(uploaded.status, 200, 'Store the synthetic transfer image');
  assert.equal((await uploaded.json()).hash, hash);
  code.messages[0].images = [
    {
      id: randomUUID(),
      hash,
      name: 'Station-map.png',
      mediaType: 'image/png',
      bytes: image.length,
    },
  ];
  const archived = largeWorkspace().conversations.map((c) => {
    c.id = randomUUID();
    c.archived = true;
    delete c.location;
    c.settings = settings;
    for (const m of c.messages) if (m.settings) m.settings = settings;
    return c;
  });
  assert(Buffer.byteLength(JSON.stringify(archived)) > 2_400_000);
  await publish(latest, daily, long, work, send, code, ...archived);
  return {
    latest,
    daily,
    long,
    work,
    send,
    code,
    async append(c) {
      c.messages.push(...pair('Update ' + String(c.messages.length), 0));
      c.updatedAt = c.messages.at(-1).createdAt;
      await publish(c);
    },
  };
}

export async function reading({ fixture: f, name, page, until, input, press, shot, send, type }) {
  const mobile = Boolean(page);
  if (page)
    await page.evaluate(() => {
      const canvas = document.querySelector('canvas');
      window.readingEvents = [];
      for (const kind of ['webglcontextlost', 'webglcontextrestored']) {
        canvas.addEventListener(kind, () => window.readingEvents.push(kind));
      }
    });
  const row = (n) => 'reading-row-' + n;
  const button = (c) => 'open-' + c.id;
  const heading = (s, key) =>
    Object.keys(s.controls).find((k) => k.startsWith('work-' + key + '-'));
  const visible = (s, k) => {
    if (!s.controls[k]) return false;
    const [, y, , h] = s.controls[k],
      [, top, , height] = s.reader.bounds;
    return y + h / 2 >= top && y + h / 2 < top + height;
  };
  const tail = (s) =>
    s.reader?.following &&
    s.feed.tail &&
    !s.reader.glide &&
    !s.reader.jump &&
    Math.abs(s.feed.position - s.feed.max) < 2;
  const state = () => until((s) => s.reader?.height > 0, 'Measured chat viewport');
  const select = async (c, check = (s) => s.messages === c.messages.length) => {
    if (mobile && !(await until((s) => s.ready && !s.panel, 'Open viewer')).drawer)
      await press('open-nav');
    // Importing two dozen archived chats and six current ones can move
    // targets while each manifest entry finishes initial hydration.
    let stable = null;
    await until(
      (s) => {
        const region = s.controls[button(c)];
        if (!region || !s.controls[button(f.long)] || !s.controls[button(f.send)]) return false;
        const key = region.join(',');
        if (stable?.key !== key) stable = { key, at: Date.now() };
        return Date.now() - stable.at >= 200;
      },
      'Load ' + c.title,
      24000,
    );
    await press(button(c));
    return until(
      (s) =>
        !s.drawer &&
        !s.loadingChat &&
        check(s) &&
        s.reader?.height > 0 &&
        s.controls[row(s.feed.first)],
      'Select ' + c.title,
      24000,
    );
  };
  const key = async (name) => {
    if (page) await page.keyboard.press('Control+' + name);
    else input('ctrl' + name.toLowerCase());
  };
  const wheel = async (down, notch = 5) => {
    const {
      reader: {
        bounds: [x, y, w, h],
      },
    } = await state();
    if (page) {
      await page.mouse.move(x + w * 0.65, y + h * 0.58);
      const dy = notch * 60 * (down ? 1 : -1);
      if (name === 'webkit') {
        // Mobile WebKit has no Playwright mouse.wheel transport. Deliver an
        // equivalent DOM wheel to the actual canvas at the tested location.
        await page.evaluate(
          ([clientX, clientY, deltaY]) => {
            document.elementFromPoint(clientX, clientY).dispatchEvent(
              new WheelEvent('wheel', {
                clientX,
                clientY,
                deltaY,
                bubbles: true,
                cancelable: true,
              }),
            );
          },
          [x + w * 0.65, y + h * 0.58, dy],
        );
      } else await page.mouse.wheel(0, dy);
    } else {
      input('wheel', x + w * 0.65, y + h * 0.58, (down ? -120 : 120) * notch);
    }
  };
  const steady = async (before, description) => {
    const id = row(before.feed.first);
    const top = (s) => s.controls[id][1] - s.reader.bounds[1];
    const place = (s) => [s.feed.first, s.feed.offset, s.reader.bounds[3], s.controls[id] && top(s)];
    await pause(320);
    await until(
      (s) => s.controls[id] && Math.abs(top(before) - top(s)) < 2 && !s.reader.following,
      description,
      6500,
    ).catch(async (error) => {
      console.error(description, id, 'before and after', place(before), place(await state()));
      throw error;
    });
  };
  const away = async () => {
    await wheel(false);
    await until(
      (s) => !s.reader.following && s.reader.jump && s.controls['jump-tail'],
      'Pause on wheel',
    );
    await pause(650);
    const s = await state();
    const [x, y, w, h] = s.controls['jump-tail'],
      [left, top, width, height] = s.reader.bounds;
    assert(
      x >= left && x + w / 2 < left + width / 3 && y >= top && y + h <= top + height + 1,
      'Jump inside the reading surface',
    );
    assert(mobile ? w >= 44 && h >= 44 : w >= 32 && h >= 32, 'Jump target');
    return s;
  };
  const jump = async () => {
    await press('jump-tail');
    return await until((s) => tail(s) && !s.controls['jump-tail'], 'Jump to latest');
  };
  const arrival = async (c) => {
    await f.append(c);
    await until(
      (s) => s.messages === c.messages.length,
      'Other computer publishes a new reply',
      24000,
    );
  };

  await select(f.latest);
  await until((s) => tail(s) && s.feed.max < 2, 'A short reply fits');
  await wheel(false);
  await pause(300);
  assert(tail(await state()), 'Wheeling a fitting chat must leave it following');

  await select(f.daily);
  await key('Home');
  await until(
    (s) =>
      s.controls['day-divider-0'] && s.controls['day-divider-2'] && !s.controls['day-divider-1'],
    'Grouped dates',
  );
  await shot('reading-days');

  await select(f.long);
  const opening = await until(
    (s) => tail(s) && s.controls[row(f.long.messages.length - 1)],
    'Open 997 turns at the end',
  );
  assert(opening.feed.max > 65_000, 'The scrollbar spans the conversation');
  assert(
    Object.keys(opening.controls).filter((k) => k.startsWith('reading-row-')).length < 40,
    'Only visible rows painted',
  );
  const before = await away();
  await shot('reading-position');
  await arrival(f.long);
  await steady(before, 'Remote growth leaves the current line still');
  const settings = () => (page ? page.keyboard.press('Control+,') : input('comma'));
  await settings();
  await until((s) => s.page === 'Settings', 'Leave a paused chat for Settings');
  await settings();
  await until(
    (s) => s.page === 'Chats' && s.controls[row(before.feed.first)],
    'Return to the paused page',
  );
  await steady(before, 'Settings does not reset the reading position');
  await select(f.latest);
  await select(f.long);
  await steady(before, 'Returning to a previous chat keeps the same line');
  // Park a real, paused 997-turn view. Switching fonts on another chat
  // should invalidate its measured heights just once when it reopens.
  const { preferences } = await import('../../qa/preferences.mjs');
  const { tap } = preferences({ press, until, page, input });
  const changeMetrics = async (reset) => {
    await select(f.latest);
    await settings();
    await until(
      (s) => s.page === 'Settings' && s.controls['look-Chat-2'],
      'Adjust typography in another conversation',
    );
    if (reset) {
      await tap('look-Text-0');
      await until((s) => s.appearance.sizes[1] === 14, 'Restore chat size');
    } else {
      for (const size of [15, 16, 17]) {
        await tap('look-Chat-2');
        await until((s) => s.appearance.sizes[1] === size, 'Increase chat size');
      }
    }
    await settings();
    await until((s) => s.page === 'Chats' && s.controls[row(0)], 'Return to short reply');
    await select(f.long);
    await pause(340);
  };
  const near = row(before.feed.first + 1);
  assert(before.controls[near], 'Another visible row');
  await changeMetrics(false);
  const resized = await until(
    (s) =>
      s.controls[near] &&
      !s.reader.following &&
      s.reader.jump &&
      s.controls[near][3] > before.controls[near][3] + 1,
    'Larger text at the same parked turn',
  );
  assert(Math.abs(resized.feed.first - before.feed.first) <= 1, 'Reading the original turn');
  assert(
    Object.keys(resized.controls).filter((k) => k.startsWith('reading-row-')).length < 40,
    'No offscreen painting after font change',
  );
  await shot('reading-text');
  await changeMetrics(true);
  await until(
    (s) =>
      s.controls[near] &&
      Math.abs(s.controls[near][3] - before.controls[near][3]) < 1 &&
      !s.reader.following,
    'Original row geometry and paused intent',
  );
  await wheel(true, 24);
  await until(tail, 'Scrolling down to the end resumes following');
  await pause(360);
  await key('Home');
  await until(
    (s) => s.feed.first === 0 && s.feed.position < 2 && s.controls[row(0)] && s.reader.jump,
    'Keyboard to the first row',
  );
  await shot('reading-first');
  await jump();
  await arrival(f.long);
  await until(
    (s) => tail(s) && s.controls[row(f.long.messages.length - 1)],
    'A followed chat tracks another computer',
  );
  const close = await select(
    f.work,
    (s) => s.messages === f.work.messages.length && tail(s) && visible(s, heading(s, 'History')),
  );
  const history = heading(close, 'History');
  assert(visible(close, history), 'History summary in view');
  const y0 = close.controls[history][1];
  await press(history);
  const opened = await until(
    (s) => heading(s, 'Collapse') && !s.reader.following,
    'Opening history pauses following',
  );
  assert(Math.abs(opened.controls[history][1] - y0) < 2, 'Summary stays under the pointer');
  await key('End');
  const lower = await until(
    (s) => tail(s) && visible(s, heading(s, 'Collapse')),
    'The last history control is visible',
  );
  const collapse = heading(lower, 'Collapse');
  assert(!visible(lower, history), 'History header is above the viewport');
  const y = lower.controls[collapse][1];
  await presentation(page, shot, 'reading-history-end');
  await press(collapse);
  await until(
    (s) => !s.controls[collapse] && visible(s, history) && Math.abs(s.controls[history][1] - y) < 2,
    'Replace the lower control with its summary',
    6500,
  );
  await shot('reading-replaced');
  await key('End');
  await until((s) => tail(s) && !s.reader.gap, 'End resumes following');

  // Move the summary up from the new end, then close at the same point.
  // Temporary space below the answer may shrink but never scroll into view.
  await press(history);
  await until((s) => s.controls[collapse] && !s.reader.following, 'Reopen the long work log');
  await wheel(true, 3);
  await pause(730);
  const placed = await state();
  const target = placed.controls[history][1];
  assert(visible(placed, history) && target < y0 - 90, 'Read with the summary above the end');
  await press(history);
  const expectedGap = await until(
    (s) =>
      !s.controls[collapse] &&
      visible(s, history) &&
      s.reader.gap > 90 &&
      Math.abs(s.feed.position - s.feed.max) < 2 &&
      Math.abs(s.controls[history][1] - target) < 2,
    'Reserve space below shortened content',
    6500,
  );
  await shot('reading-space');
  // The first frame computes the missing space. The next layout includes
  // that extra padding in GPUI's estimated scrollbar extent.
  const held = await state();
  assert(Math.abs(held.controls[history][1] - target) < 2);
  assert(Math.abs(held.feed.position - held.feed.max) < 2);
  assert(Math.abs(held.reader.gap - expectedGap.reader.gap) < 2);
  await wheel(true, 5);
  await pause(520);
  const down = await state();
  assert(
    Math.abs(down.feed.position - held.feed.position) < 2 &&
      Math.abs(down.controls[history][1] - target) < 2 &&
      Math.abs(down.reader.gap - held.reader.gap) < 2,
    'Space cannot scroll farther down',
  );
  await wheel(false, 1);
  await pause(620);
  const moved = await state();
  const amount = held.feed.position - moved.feed.position;
  assert(
    amount > 5 && Math.abs(moved.reader.gap - (held.reader.gap - amount)) < 2,
    'Upward motion consumes the same space',
  );
  await key('End');
  await until((s) => tail(s) && !s.reader.gap, 'Discard temporary space');

  const ready = await select(f.send, (s) => s.messages >= 40);
  const old = await away();
  const trace = page && process.argv.includes('--trace-reading');
  const requests = [];
  const observe = request => {
    if (new URL(request.url()).pathname !== '/v1/state/chats') return;
    const raw = request.postData();
    if (!raw) return;
    const { ids, full, light } = JSON.parse(raw);
    if (ids?.includes(f.send.id)) requests.push([light === true, full?.includes(f.send.id) === true]);
  };
  if (page) page.on('request', observe);
  if (page) await page.evaluate((first) => {
    const sample = () => {
      const s=window.studioFrame;
      if (!s?.feed || !s?.reader) return;
      const frame = [s.messages, +s.loadingChat, s.draft, s.reader.height,
        s.feed.first, s.feed.offset, s.reader.runs[0]?.[2],
        ...[first, first+1].map(i => s.controls['reading-row-'+i]?.slice(1,4))];
      const text = JSON.stringify(frame);
      if (text !== window.lastPlace) {
        window.lastPlace = text;
        window.positionChanges.push(frame);
      }
      window.placeRequest = requestAnimationFrame(sample);
    };
    window.positionChanges = [];
    sample();
  },old.feed.first);
  await send('Check the next station.');
  await until(
    (s) => s.messages === ready.messages + 2 && s.outcome === 'complete' && !s.saving,
    'Reply while reading',
    24000,
  );
  try {
    await steady(old, 'Sending above the end preserves position');
  } finally {
    if (page) {
      page.off('request', observe);
      const positions = await page.evaluate(() => {
        cancelAnimationFrame(window.placeRequest);
        return window.positionChanges;
      });
      if (trace) console.log(name, 'Reader transitions', JSON.stringify(positions), 'requests', requests);
      assert(positions.length, 'Observe at least one frame while sending');
      assert(positions.every(([,light]) => !light), 'No temporary work placeholder on the open reply');
      assert(requests.length > 0, 'Observe the remote update for the selected chat');
      assert(requests.every(([page,full]) => page && full), 'An open chat must not need a second read');
    }
  }
  await jump();
  const { selectVisibleRows, selectAcrossRows } = await import('./selection.mjs');
  if (page) {
    const { exerciseMotion } = await import('./motion.mjs');
    await exerciseMotion({ page, until, shot, tail, send });
    assert.equal((await state()).messages, ready.messages + 6, 'Both modes continued');
  } else {
    await send('Continue from here.');
    await until(
      (s) => s.messages === ready.messages + 4 && s.outcome === 'complete' && !s.saving && tail(s),
      'Send from the end and follow the reply',
      24000,
    );
  }
  await shot('reading-follow');
  if (page) await selectAcrossRows({ page, until, select, key, shot, f, name, type });
  else await selectVisibleRows({ f, select, key, until, input, shot });
  if (page) {
    const { rotation } = await import('./rotation.mjs');
    await select(f.long);
    await key('End');
    await until(tail, 'Restore tail for rotation');
    await rotation({
      page,
      name,
      shot,
      until,
      tail,
      presentation,
      state,
      select,
      f,
      key,
      wheel,
      steady,
    });
  }
  console.log(
    name,
    '997 turns, dates, wheel, keys, disclosure, remote growth, position and send passed',
  );
}
