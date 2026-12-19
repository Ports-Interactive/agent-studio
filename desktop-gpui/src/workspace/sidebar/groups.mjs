// Run through workspace-native.mjs with the disposable loopback service.
// Reuse the 1.x heavy-workspace conversations, never a user's profile.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { createRequire } from 'node:module';
import { setTimeout as pause } from 'node:timers/promises';
import { largeWorkspace } from '../../../../tests/large-workspace.ts';
import { testDevice } from '../../../relay-client/tests/fixture.mjs';

const button = (id) => 'open-' + id;
const group = (id) => 'group-section-' + id;
const pins = 'group-pinned-false';
const folder = (host, path) =>
  group(host.computerId) +
  '-' +
  [host.computerId, host.environmentId, host.environmentId, path].join('/');
const ordered = (s, ...keys) =>
  keys.every(
    (k, i) => s.controls[k]?.[1] > 0 && (!i || s.controls[k][1] > s.controls[keys[i - 1]][1]),
  );

function assertRhythm(s, first, second, computer, touch) {
  const near = (got, expected, what) =>
    assert(Math.abs(got - expected) <= 1, `${what} was ${got}px, expected ${expected}px`);
  const [, section, , sectionHeight] = s.controls[pins];
  const [, y0, , height] = s.controls[first];
  const [, y1] = s.controls[second];
  const [, y2, , computerHeight] = s.controls[computer];
  near(sectionHeight, touch ? 44 : 28, 'Pinned heading');
  near(y0 - section, sectionHeight, 'First pinned row');
  near(height, touch ? 44 : 30, 'Pinned row hit height');
  near(y1 - y0, height + 1, 'Pinned row spacing');
  near(y2 - y1, height + 14, 'Computer margin');
  near(computerHeight, sectionHeight, 'Computer hit height');
}

async function publish(peer, edits) {
  const { revision } = await peer.call('v1/state/revision');
  const result = await peer.call('v1/state/patch', { revision, ...edits });
  assert(!result.conflict, 'Another test writer edited the same workspace');
}

async function seed(service) {
  const peer = testDevice(service);
  const deadline = Date.now() + 18000;
  let meta;
  do {
    const { revision } = await peer.call('v1/state/revision');
    if (revision > 0) {
      const response = await peer.call('v1/state/meta');
      if (response.meta?.fleet?.connections?.length) {
        meta = response.meta;
        break;
      }
    }
    await pause(120);
  } while (Date.now() < deadline);
  assert(meta?.fleet, 'Wait for first publication from the isolated Windows host');
  const initial = await peer.call('v1/state/manifest');
  assert.equal(Object.keys(initial.chats).length, 0);
  const stamp = Date.now();
  const at = (minutes) => new Date(stamp - minutes * 60_000).toISOString();
  const upsert = [];
  const host = (name, account, platform) => {
    const environmentId = randomUUID(),
      computerId = randomUUID();
    const connectionId = randomUUID(),
      accountId = randomUUID();
    meta.fleet.computers.push({ id: computerId, name });
    meta.fleet.environments.push({
      id: environmentId,
      computerId,
      name: name + ' desktop',
      platform,
    });
    meta.fleet.accounts.push({
      id: accountId,
      name: account,
      provider: 'claude',
      purpose: 'personal',
    });
    meta.fleet.connections.push({
      id: connectionId,
      environmentId,
      accountId,
      profile: 'isolated',
    });
    return { environmentId, computerId, connectionId };
  };
  const a = host('Aster', 'Ivy', 'windows');
  const b = host('Boreal', 'Larch', 'linux');
  const row = (machine, path, title, age, archived = false) => {
    const id = randomUUID(),
      createdAt = at(age);
    const settings = {
      provider: 'claude',
      model: 'sonnet',
      reasoning: 'high',
      instructions: '',
      connectionId: machine.connectionId,
    };
    const message = (role, text) => ({
      id: randomUUID(),
      createdAt,
      role,
      status: 'complete',
      blocks: [{ type: 'markdown', text }],
      ...(role === 'assistant' ? { runId: randomUUID(), settings } : {}),
    });
    const chat = {
      id,
      title,
      createdAt,
      updatedAt: createdAt,
      archived,
      settings,
      titleStatus: 'generated',
      messages: [message('user', 'Read the briefing.'), message('assistant', 'The dock is clear.')],
    };
    if (path)
      chat.location = {
        computerId: machine.computerId,
        environmentId: machine.environmentId,
        path,
      };
    upsert.push(chat);
    return chat;
  };
  const north = 'C:\\Maps\\North',
    south = 'C:\\Maps\\South';
  const pinA = row(a, north, 'Weather report', 8);
  const pinB = row(b, '/maps/North', 'Chart review', 9);
  meta.pins = [
    { conversationId: pinA.id, at: at(3) },
    { conversationId: pinB.id, at: at(4) },
  ];
  const beacon = row(a, north, 'Glass lake', 10);
  const twin = row(a, south, 'Field notes', 11);
  const stand = row(b, '', 'Dock audit', 12);
  const another = row(b, '/maps/North', 'Anchor lights', 13);
  const queue = Array.from({ length: 80 }, (_, i) =>
    row(b, '/maps/Atlas', 'Atlas page ' + (i + 1), 14 + i),
  );
  const session = { id: randomUUID(), environmentId: b.environmentId, startedAt: at(300) };
  meta.appSessions = [...(meta.appSessions ?? []), session];
  const west = row(a, north, 'Western passage', 180, true);
  const east = row(b, '/maps/North', 'Eastern passage', 181, true);

  // Leave all 64 complete replies, diffs and tool blocks intact. Only the
  // execution location and date change to match this isolated workspace.
  const large = largeWorkspace().conversations;
  for (const [index, chat] of large.entries()) {
    chat.settings.connectionId = a.connectionId;
    chat.location.computerId = a.computerId;
    chat.location.environmentId = a.environmentId;
    chat.createdAt = chat.updatedAt = at((40 - index) * 1440);
    chat.archived = true;
    for (const message of chat.messages) {
      message.createdAt = chat.createdAt;
      if (message.settings) message.settings.connectionId = a.connectionId;
    }
    upsert.push(chat);
  }
  assert(Buffer.byteLength(JSON.stringify(large)) > 2_400_000);
  await publish(peer, { meta, upsert });
  let glass = beacon;
  return {
    total: upsert.length,
    pinA: button(pinA.id),
    pinB: button(pinB.id),
    a: group(a.computerId),
    b: group(b.computerId),
    north: folder(a, north),
    south: folder(a, south),
    atlas: folder(b, '/maps/Atlas'),
    stand: button(stand.id),
    another: button(another.id),
    first: button(beacon.id),
    second: button(twin.id),
    queue: queue.map((c) => button(c.id)),
    session: group(session.id),
    addComputer: 'add-section-' + a.computerId,
    addHistoryProject:
      'add-section-' +
      session.id +
      '-' +
      [a.computerId, a.environmentId, a.environmentId, north].join('/'),
    west: button(west.id),
    east: button(east.id),
    long: large.slice(0, 2).map((c) => button(c.id)),
    current: () => button(glass.id),
    async checkDraft(project, write, erase) {
      // The session was recorded by B. A and B both have a project
      // called North, so checking just the visible folder is insufficient.
      const text = project ? 'North placement' : 'Computer placement';
      const waitFor = async (test, message) => {
        const deadline = Date.now() + 24000;
        do {
          const { drafts } = await peer.call('v1/drafts/read', { since: 0 });
          const row = drafts.find(test);
          if (row) return row;
          await pause(110);
        } while (Date.now() < deadline);
        throw Error(message);
      };
      await write(text);
      const row = await waitFor(
        (d) => d.key.startsWith('scratch:') && d.text === text,
        'Persist a placed scratch from the sidebar action',
      );
      const { computerId, environmentId, connectionId } = a;
      const scratch = row.scratch;
      assert.equal(scratch.computerId, computerId);
      assert.equal(scratch.location.computerId, computerId);
      assert.equal(scratch.location.environmentId, environmentId);
      assert.equal(scratch.location.path, project ? north : '');
      if (scratch.settings?.connectionId) assert.equal(scratch.settings.connectionId, connectionId);
      await erase();
      await waitFor(
        (d) => d.key === row.key && d.cleared,
        'Discard the synthetic scratch before switching contexts',
      );
    },
    async placed(key) {
      const deadline = Date.now() + 16000;
      do {
        const { meta } = await peer.call('v1/state/meta');
        const chats = meta.sidebarOrder?.chats ?? [];
        const index = chats
          .toSorted((a, b) => (a.rank < b.rank ? -1 : 1))
          .findIndex((c) => button(c.id) === key);
        if (index > 5) return;
        await pause(180);
      } while (Date.now() < deadline);
      throw Error('The remote replica never received the placement after the edge drag');
    },
    async swap() {
      const other = glass === beacon ? twin : beacon;
      glass.title = 'Field notes';
      other.title = 'Glass lake';
      glass = other;
      await publish(peer, { upsert: [beacon, twin] });
      return button(glass.id);
    },
  };
}

async function filters({ fixture: f, press, until, shot, type, erase }) {
  const verifyPlace = (project) =>
    f.checkDraft(
      project,
      async (text) => {
        await press('composer-text');
        await type(text);
        await until(
          (s) => s.draft === text.length && s.composition.scratches === 1 && !s.composition.send,
          'Draft reaches the offline computer without enabling Send',
        );
      },
      async () => {
        await erase();
        await until((s) => !s.draft && !s.composition.scratches, 'Remove the temporary row');
      },
    );
  const check = async (phrase, yes, no = []) => {
    await press('nav-search');
    await type(phrase);
    const matches = await until(
      (s) =>
        !s.navigation.searching &&
        s.controls['clear-search'] &&
        yes.every((id) => s.controls[id]) &&
        no.every((id) => !s.controls[id]),
      'Filter by ' + phrase,
    );
    return matches;
  };
  const clear = async () => {
    await press('clear-search');
    await until(
      (s) => !s.navigation.searching && !s.controls['clear-search'],
      'Restore all groups',
    );
  };
  // Search reveals children even for groups deliberately left collapsed.
  const empty = await check('no-places-886', ['nav-empty'], [f.a, f.b, f.pinA, f.pinB]);
  const [, , width, height] = empty.controls['nav-empty'];
  // Probe.bounds sees the content inside the 1px border. Reconstruct the
  // 36px outer square and allow only the subpixel snap at fractional DPI.
  assert(Math.abs(width + 2 - 36) < 1 && Math.abs(height + 2 - 36) < 1);
  assert(!Object.keys(empty.controls).some((id) => /^open-[a-f0-9-]{36}$/.test(id)));
  await shot('groups-empty');
  await clear();
  await check('North', [f.a, f.b, f.first, f.another], [f.stand]);
  await clear();
  await check('Boreal', [f.stand, f.another], [f.a]);
  await clear();
  await check('Ivy', [f.first, f.second], [f.b]);
  await clear();
  const old = f.current();
  const other = old === f.first ? f.second : f.first;
  await check('Glass lake', [old], [other]);
  const expected = await f.swap();
  assert.equal(expected, other);
  await until(
    (s) => !s.saving && !s.navigation.searching && s.controls[expected] && !s.controls[old],
    'Apply a remote rename to the existing filter without retyping',
  );
  await shot('groups-renamed');
  await clear();
  // The filter temporarily expands folded parents. Opening a hit must
  // reveal both ancestors permanently once the query has gone away.
  const projectKey = expected === f.first ? f.north : f.south;
  await press(projectKey);
  await until((s) => s.controls[f.a] && !s.controls[expected], 'Fold the matching project');
  await press(f.a);
  await until((s) => !s.controls[projectKey], 'Fold the matching computer as well');
  const filtered = await check('Glass lake', [expected], [old]);
  await press(expected);
  const opened = await until(
    (s) => !s.drawer && !s.navigation.history && s.messages === 2 && s.session !== filtered.session,
    'Open a chat with both ancestors folded',
  );
  if (filtered.drawer) await press('open-nav');
  await clear();
  await until(
    (s) => s.controls[f.a] && s.controls[projectKey] && s.controls[expected],
    'The selected hit remains visible after clearing the filter',
  );
  await press(f.north);
  await until((s) => !s.controls[f.first], 'Fold North before starting there from History');
  await press(f.a);
  await until((s) => !s.controls[f.north], 'Fold Aster before switching tabs');
  await press('History');
  await until(
    (s) => s.navigation.history && ordered(s, f.session, f.west) && ordered(s, f.session, f.east),
    'Group two computers by app start',
  );
  const retained = await until(
    (s) => s.navigation.history && s.messages === 2,
    'Preserve selection across tabs',
  );
  assert.equal(retained.session, opened.session);
  await shot('groups-session');
  await check('Western passage', [f.addHistoryProject, f.west], [f.east]);
  // History is grouped by recorder. Start in the folder's own computer
  // even though a different computer recorded the session.
  const session = await until((s) => s.controls[f.addHistoryProject], 'History folder action');
  await press(f.addHistoryProject);
  const project = await until(
    (s) =>
      !s.drawer &&
      s.session !== session.session &&
      s.composition.scratch &&
      s.composition.project &&
      s.composition.placed &&
      !s.navigation.history,
    'Start a fresh draft in the History folder',
  );
  await shot('groups-from-history');
  await verifyPlace(true);
  if (session.drawer) await press('open-nav');
  await until(
    (s) =>
      !s.controls['clear-search'] &&
      s.controls[f.addComputer] &&
      s.controls[f.north] &&
      s.controls[f.first],
    'The project action clears the filter and reveals both ancestors',
  );
  await press(f.addComputer);
  await until(
    (s) =>
      !s.drawer &&
      s.session !== project.session &&
      s.composition.scratch &&
      !s.composition.project &&
      s.composition.placed,
    'Computer action starts on Standalone, separate from the last folder',
  );
  await verifyPlace(false);
  if (session.drawer) await press('open-nav');
  await press('History');
  await until(
    (s) => s.navigation.history && ordered(s, f.session, f.west) && ordered(s, f.session, f.east),
    'History still contains both original chats after creating two scratch drafts',
  );
  const long = await check('update module 16.', f.long, [f.west, f.east]);
  assert.equal(
    Object.keys(long.controls).filter((key) => /^open-[a-f0-9-]{36}$/.test(key)).length,
    2,
  );
  await shot('groups-long');
  await press(f.long[0]);
  await until(
    (s) => !s.drawer && s.messages === 34 && s.outcome === 'complete',
    'Open the 17-turn search result',
  );
  await shot('groups-chat');
}

// Check actual desktop ink. A correctly sized but displaced scrollbar
// otherwise passes every row-bounds check while covering the footer.
function scrollRail(s, capture) {
  const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');
  const [a, b] = ['groups-initial', 'groups-end'].map((name) => PNG.sync.read(capture(name)));
  const [x, y, w, h] = s.controls['nav-rail'];
  const z = s.scale,
    dx = (a.width - s.width * z) / 2;
  const right = Math.round((x + w) * z + dx);
  const top = Math.round(y * z),
    bottom = Math.round((y + h) * z);
  const boundary = Math.round((h * z) / 3);
  assert.equal(a.width, b.width);
  assert.equal(a.height, b.height);
  const run = (col, start, end, sign) => {
    let longest = 0,
      current = 0;
    for (let i = start; i < end; i++) {
      const pos = 4 * (i * a.width + col);
      current = (a.data[pos] - b.data[pos]) * sign > 4 ? current + 1 : 0;
      longest = Math.max(longest, current);
    }
    return longest;
  };
  const match = [];
  for (let x = right - Math.ceil(13 * z); x < right; x++) {
    const upper = run(x, top, top + boundary, 1);
    const lower = run(x, bottom - boundary, bottom, -1);
    if (Math.min(upper, lower) >= 16 * z) match.push(x);
  }
  assert(match.length >= z, 'Desktop scroll thumb should travel inside the list');
  const col = match[Math.floor(match.length / 2)];
  assert(run(col, bottom + 2, a.height, 1) < 10 * z, 'Thumb cannot cover the footer');
  return [(col - dx) / z, y + 0.26 * h];
}

export async function nativeGroups({
  service,
  press,
  until,
  shot,
  input,
  type,
  saved,
  click,
  capture,
}) {
  const f = await seed(service);
  const initial = await until(
    (s) =>
      s.chats === f.total &&
      !s.saving &&
      ordered(s, f.pinA, f.pinB, f.a, f.north, f.first, f.south, f.second, f.b, f.stand, f.another),
    'Save the heavy workspace with pinned, standalone and project chats',
    90000,
  );
  const liveRows = Object.keys(initial.controls).filter((key) => /^open-[a-f0-9-]{36}$/.test(key));
  assert(liveRows.length < f.queue.length, 'Inactive rows should stay virtual');
  assertRhythm(initial, f.pinA, f.pinB, f.a, false);
  await shot('groups-initial');
  const cursor = async (key, index) => {
    input(key);
    await until(
      (s) => s.navigation.keyboard && s.navigation.focused && s.navigation.index === index,
      key + ' at row ' + index,
    );
  };
  await press('Active');
  await until((s) => s.navigation.focused, 'Focus the navigation list');
  input('end');
  await until((s) => s.controls[f.queue.at(-1)] && !s.controls[f.pinA], 'Reach the virtual end');
  await shot('groups-end');
  await click(...scrollRail(initial, capture));
  await until(
    (s) => !s.controls[f.queue.at(-1)] && !s.panel && !s.messages,
    'Clicking the rail scrolls the list without opening a conversation',
  );
  await press('Active');
  await until((s) => s.navigation.focused, 'Restore keyboard focus to the list');
  await cursor('home', 0);
  await cursor('down', 1);
  input('altdown');
  await until((s) => !s.saving && ordered(s, f.pinB, f.pinA), 'Reorder only the pinned rows');
  const { desktopReorder } = await import('./drag.mjs');
  await desktopReorder({ f, until, input, shot });
  await press(pins);
  await until(
    (s) => !s.controls[f.pinA] && ordered(s, f.a, f.b, f.stand),
    'Fold the pinned section',
  );
  await press(f.b);
  await until(
    (s) => !s.controls[f.stand] && !s.controls[f.pinA] && ordered(s, f.a, f.b),
    'Collapse pins and second computer',
  );
  await press('Active');
  await cursor('home', 0);
  await cursor('down', 1);
  input('altdown');
  await until(
    (s) => !s.saving && s.navigation.index === 2 && ordered(s, f.b, f.a, f.north, f.first),
    'Move the whole computer with its children',
  );
  await cursor('down', 3);
  input('altdown');
  await until(
    (s) => !s.saving && ordered(s, f.b, f.a, f.south, f.second, f.north, f.first),
    'Move the whole project within the computer',
  );
  await press(pins);
  await until(
    (s) => ordered(s, f.pinB, f.pinA, f.b, f.a, f.second, f.first),
    'Remember the pin order',
  );
  await shot('groups-moved');
  await filters({
    fixture: f,
    press,
    until,
    shot,
    type,
    erase: () => {
      input('selectall');
      input('backspace');
    },
  });
  await press('clear-search');
  await press('Active');
  await until(
    (s) => !s.navigation.history && ordered(s, f.pinB, f.pinA, f.b, f.a, f.second, f.first),
    'Return to active groups',
  );
  const { chats, meta } = saved();
  assert.equal(chats.length, f.total);
  assert(
    chats.find((c) => button(c.id) === f.long[0]).messages.some((m) => m.fileChanges?.edits.length),
  );
  for (const key of ['pinned', 'computers', 'folders']) assert(meta.sidebarOrder[key]?.length, key);
  console.log(
    'Windows grouped history, standalone, virtual tail, pin/computer/folder movement and reactive search passed',
  );
  return f;
}

async function edgeDrag(f, page, press, until, screen) {
  // Collapse the pins to expose the long list on a 390px phone.
  await press(pins);
  const first = await until(
    (s) => s.controls[f.atlas] && !s.controls[f.pinA] && f.queue.some((id) => s.controls[id]),
    'Find the first Atlas page',
  );
  const visible = f.queue
    .filter((id) => first.controls[id])
    .sort((a, b) => first.controls[a][1] - first.controls[b][1]);
  const row = visible[0];
  const [x, y, w, h] = first.controls[row];
  const left = x + w / 2;
  await page.mouse.move(left, y + h / 2);
  await page.mouse.down();
  await page.mouse.move(left, first.height - 77, { steps: 10 });
  try {
    await until(
      (s) =>
        s.navigation.pressed && f.queue.some((id, i) => i > visible.length + 5 && s.controls[id]),
      'Auto-scroll past the viewport during a pointer drag',
    );
    await screen('groups-edge');
  } finally {
    await page.mouse.up();
  }
  await until((s) => !s.navigation.pressed && !s.saving, 'Release the pointer after scrolling');
  await f.placed(row);
  await press('Active');
  await page.keyboard.press('Home');
  await until(
    (s) => s.controls[f.b] && s.controls[pins] && !s.controls[row],
    'Scroll back to the top',
  );
  await press(pins);
  await until(
    (s) => ordered(s, f.pinB, f.pinA, f.b),
    'Reopen the pins before folding the computer',
  );
}

export async function viewerGroups({ desktop, page, button: press, until, screen, name }) {
  const f = desktop.groups;
  await until((s) => s.chats === f.total, 'Read every conversation page', 90000);
  await press('open-nav');
  const synced = await until(
    (s) => ordered(s, f.pinB, f.pinA, f.b, f.stand, f.another),
    'Receive desktop pin and computer order',
  );
  assertRhythm(synced, f.pinB, f.pinA, f.b, true);
  await screen('groups-synced');
  const { checkReorder } = await import('./drag.mjs');
  await checkReorder({ f, page, until, screen });
  await edgeDrag(f, page, press, until, screen);
  await press(f.b);
  const parents = await until(
    (s) =>
      !s.controls[f.stand] && ordered(s, f.b, f.a) && s.controls[f.north] && s.controls[f.south],
    'Collapse the long computer and expose the other folders',
  );
  const [upper, lower] = [f.north, f.south].sort(
    (a, b) => parents.controls[a][1] - parents.controls[b][1],
  );
  const [x, y, w, h] = parents.controls[lower];
  if (name === 'chromium') {
    const touch = await page.context().newCDPSession(page);
    await touch.send('Input.dispatchTouchEvent', {
      type: 'touchStart',
      touchPoints: [{ x: x + w / 2, y: y + h / 2 }],
    });
    try {
      await until((s) => s.panel && s.controls['move-up'], 'Long press to move a project');
    } finally {
      await touch.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    }
    await screen('groups-menu');
    await press('move-up');
  } else {
    await page.mouse.move(x + w / 2, y + h / 2);
    await page.mouse.down();
    await page.mouse.move(x + w / 2, parents.controls[upper][1] + 5, { steps: 12 });
    try {
      await until(
        (s) => s.controls['nav-lift']?.[3] > h && ordered(s, lower, upper),
        'A project lifts all of its descendants',
      );
      await screen('groups-project-lift');
    } finally {
      await page.mouse.up();
    }
  }
  const moved = (s) =>
    !s.panel && !s.saving && !s.navigation.landing && ordered(s, f.b, f.a, lower, upper);
  await until(moved, 'Move a folder without changing computers');
  await desktop.until(moved, 'Persist the folder movement on the desktop');
  await screen('groups-moved');
  await filters({
    fixture: f,
    press,
    until,
    shot: screen,
    type: (query) => page.keyboard.insertText(query),
    erase: async () => {
      await page.keyboard.press('Control+a');
      await page.keyboard.press('Backspace');
    },
  });
  console.log(name, 'paired large history, reactive query, group gestures and edge drag passed');
}
