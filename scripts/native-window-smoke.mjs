// Native check of the 2.0 window: a build of native/ with a QA
// identity runs on a Windows desktop of its own and in a home of its own (native-app.mjs). It opens
// on seeded chats, unfolds a day at the end of their list, shows one, opens and closes a call near the
// end of another, has chats and pages take turns in the tab that shows and goes back in it, shows the pictures
// an agent looked at, hides in the tray as its window closes, comes back for a second launch, builds its window
// again, and ends once told not to stay in the tray. The chat it snoozed is back at its next start, where the list
// closes up at once as its card is put away. One with nothing new stays on Now until it is moved to History
// there, and the page stays as that is taken back.
//
//   node scripts/native-window-smoke.mjs [--keep]   Builds first; --keep leaves the home and pictures.
//
// On a Mac its window shows on the screen for these two minutes (mac-desktop.mjs), and nobody should use it then.
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { writePng } from '../native/pictures/png.mjs';
import {
  build,
  freshHome,
  keepResult,
  leaveHome,
  onMac,
  pass,
  running,
  seedChats,
  sleep,
  stage,
  until,
  windowOf,
} from './native-app.mjs';

if (process.platform !== 'win32' && !onMac) throw new Error('This check needs Windows or a Mac.');
const qa = resolve(import.meta.dirname, '../artifacts/native-window-qa');

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);

/** A chat longer than the window, whose last reply read two files. */
function worked() {
  const id = '00000000-0000-4000-8000-00000000abcd';
  const settings = { provider: 'claude', model: 'opus', reasoning: '', instructions: '' };
  const createdAt = '2026-12-20T13:00:00.000Z';
  const said = (text) => ({ type: 'markdown', text });
  const read = (tool, path) => ({
    type: 'activity',
    text: 'Read',
    tool: {
      ...{ id: tool, revision: 1, category: 'tool', name: 'Read', operation: 'read', path },
      ...{ status: 'complete', facts: [], sources: [], agents: [] },
      output: { lines: 60, bytes: 900 },
    },
  });
  const message = (at, role, blocks) => ({
    id: `00000000-0000-4000-8000-00000000${at + 10}00`,
    ...{ role, status: 'complete', createdAt, blocks },
    ...(role === 'assistant' && {
      runId: `00000000-0000-4000-8000-00000000${at + 10}01`,
      settings,
      modelName: 'Opus 5.6',
    }),
  });
  const turn = (at, blocks) => [
    message(at, 'user', [said('And then?')]),
    message(at + 1, 'assistant', blocks),
  ];
  const long = [said('It goes on for some lines. '.repeat(40))];
  const files = [read('app', 'C:\\studio\\app.ts'), read('menu', 'C:\\studio\\menu.ts')];
  const messages = [0, 2, 4, 6].flatMap((at) => turn(at, long));
  messages.push(...turn(8, [...files, said('The menu closes too early.')]));
  const lines = Array.from({ length: 60 }, (_, line) => `line ${line} of the menu`);
  keepResult(data, {
    ...{ run: messages.at(-1).runId, tool: 'menu', conversation: id },
    stdout: lines.join('\n'),
  });
  return { id, title: 'Read the menu', settings, createdAt, updatedAt: createdAt, messages };
}

/** A chat whose agent looked at two pictures, one after another, as Claude Code's Read of them is kept. */
function looked() {
  const id = '00000000-0000-4000-8000-00000000abce';
  const [run, width, height] = ['00000000-0000-4000-8000-00000000abcf', 960, 600];
  const settings = { provider: 'claude', model: 'opus', reasoning: '', instructions: '' };
  const createdAt = '2026-12-20T14:00:00.000Z';
  const message = (own) => ({ ...own, status: 'complete', createdAt });
  const looks = ['before', 'after'].map((name, at) => {
    const pixels = Buffer.alloc(width * height * 4, 255);
    for (let i = 0; i < pixels.length; i += 4) pixels.set([200 - 160 * at, 90 + 80 * at, 60], i);
    const tool = `look-${name}`;
    const pictures = [writePng({ width, height, data: pixels })];
    keepResult(data, { run, tool, conversation: id, pictures });
    return {
      type: 'activity',
      text: 'View image',
      tool: {
        ...{ id: tool, revision: 1, category: 'tool', name: 'View image', operation: 'viewImage' },
        ...{ path: `C:\\studio\\${name}.png`, status: 'complete' },
        ...{ facts: [], sources: [], agents: [], output: { lines: 0, bytes: 0, images: 1 } },
      },
    };
  });
  const said = (text) => ({ type: 'markdown', text });
  const messages = [
    message({ id: `${id}-1`, role: 'user', blocks: [said('Is the page right?')] }),
    message({
      ...{ id: `${id}-2`, role: 'assistant', runId: run, settings, modelName: 'Opus 5.6' },
      blocks: [...looks, said('It is, since the change.')],
    }),
  ];
  return { id, title: 'Look at the page', settings, createdAt, updatedAt: createdAt, messages };
}
const [first, ...beside] = seedChats(data, 60, [worked(), looked()]);
// The tabs of a window of 2.0.2, which kept each for what was done in it.
const kept = [beside[0], first, beside[1]].map(({ id }) => ({
  ...{ place: { page: 'chat', id }, keeps: true, shows: id === first.id },
}));
const values = { 'agent-studio.tabs': JSON.stringify({ version: 1, tabs: kept }) };
writeFileSync(join(data, 'device-settings.json'), JSON.stringify({ version: 1, values }));
const { desktop, start, close } = stage(home);
try {
  const app = await start();
  const window = windowOf(desktop, app);
  const picture = (name) => window.picture(join(qa, 'pictures', `${name}.png`));

  const opened = await until('The window', window.shown);
  await window.activate();
  // A start moves the chats of the last one to History.
  await window.click('TabItem', /^History/);
  const row = await window.find('Button', new RegExp(`^${first.title}`));
  await picture('opened');
  pass(`the window opens on the chats, ${opened.width} by ${opened.height} pixels`);

  // At the end of their list a day unfolds where it is, and folds again over blank space.
  const middle = [row.x + row.width / 2, opened.y + opened.height / 2].map(Math.round);
  await desktop.wheel(...middle, -60);
  await sleep(1000);
  const listed = async () => {
    const parts = await window.parts('Button', /./);
    const own = parts.filter(
      ({ x, y, width }) => width && x < row.x + row.width && y > row.y - 200,
    );
    return own.map(({ name, y, expanded }) => ({ name, y, expanded }));
  };
  const isChat = ({ name }) => /^(Fix the flaky|Plan the release|Why the badge)/.test(name);
  const all = await listed();
  const days = await window.parts('Button', /./);
  // macOS hears nothing of what is folded (AccessKit): there it is a line of the list that ends in a count.
  const isDay = ({ name, y }) => / \d+$/.test(name) && !isChat({ name }) && y > row.y;
  const folded = days.filter(
    (part) => (onMac ? isDay(part) : part.expanded === 'Collapsed') && part.x < row.x + row.width,
  );
  const group = folded.at(-1);
  const above = (rows) => rows.filter((part) => part.y <= group.y && isChat(part));
  assert(above(all).length > 5, `only ${above(all).length} rows are above the last group`);
  await window.press(group);
  // The first time takes it a moment longer.
  const unfolded = await until('What the day holds', async () => {
    const now = await listed();
    return now.length > all.length && now;
  });
  assert.deepEqual(above(unfolded), above(all), 'something above moved as it unfolded');
  await picture('day-unfolded');
  await window.press(group);
  await until('The day folded', async () => (await listed()).length === all.length);
  assert.deepEqual(await listed(), all, 'something moved as it folded');
  await desktop.wheel(...middle, 60);
  await sleep(1000);
  pass(
    `a day unfolds and folds where it is at the end of the list, ${above(all).length} rows above it`,
  );

  await window.press(row);
  await picture('chat');

  // Snoozed where it is, in History, the chat stands atop the others there.
  await window.click('Button', 'More');
  await window.click('MenuItem', 'Snooze');
  const stands = async (at) => {
    const heading = await at.find('Button', 'Snoozed 1');
    const snoozed = await at.find('Button', `${first.title}, Standalone, snoozed`);
    const [others] = await at.parts('Button', /^(Fix the flaky|Plan the release|Why the badge)/);
    assert.equal(others.name, snoozed.name, 'another chat stands above it');
    const below = snoozed.y - heading.y;
    assert(below > 0 && below < 2 * heading.height, `it stands ${below} below its heading`);
  };
  await stands(window);
  await picture('snoozed');
  pass('a chat snoozed in History stands atop it');

  // What a call opens and closes near the chat's end leaves its row where it is, also once what it
  // returned was read.
  await window.click('Button', /^Read the menu/);
  await window.click('Button', /^Work history/);
  await window.click('Button', /^Read 2 files/);
  // At its end, where what closes leaves blank space.
  await window.click('Button', 'To the end');
  const read = /menu\.ts 1–60/;
  const call = async () => (await window.find('Button', read)).y;
  // Once the view, which glides there, has come to rest.
  let place;
  await until('The end', async () => {
    const before = place;
    await sleep(400);
    return (place = await call()) === before;
  });
  for (const opens of [true, false, true, false]) {
    await window.click('Button', read);
    const reads = async () => (await window.parts(/./, 'File content text')).length > 0;
    await until(
      `What it returned ${opens ? 'shows' : 'is gone'}`,
      async () => (await reads()) === opens,
    );
    if (opens) await picture('call-open');
    const now = await call();
    const does = opens ? 'opens' : 'closes';
    assert(Math.abs(now - place) <= 1, `it moved from ${place} to ${now} as it ${does}`);
  }
  pass('a call near the end of a chat opens and closes where it is');

  // Chats, a new one and a page take turns in the tab that shows, whatever others are open.
  const tabs = async (of = window) => {
    const { y, height } = await of.find('Button', 'New tab');
    const all = await of.parts('TabItem', /./);
    return all.filter((tab) => tab.width && tab.y < y + height).map(({ name }) => name);
  };
  const turns = async (name) => {
    const open = [beside[0].title, name, beside[1].title];
    await until(`${name} alone in its tab`, async () => `${await tabs()}` === `${open}`);
  };
  const ctrl = async (key) => {
    await window.activate();
    await window.key(key.charCodeAt(0), [0x11, 0xa2]);
  };
  await turns('Read the menu');
  await ctrl('N');
  await turns('New chat');
  await window.openChat('Read the menu');
  await window.click('Button', 'Settings');
  await turns('Settings');
  await picture('tabs');
  await ctrl('W');
  await turns('Read the menu');
  pass('chats, a new one and a page take turns in one tab, and a page that closes gives it back');

  // What goes back shows what the tab did before, by its key as by its arrow, which says what that is.
  const back = (to, of = window) => of.find('Button', new RegExp(`^Back to ${to} \\(`));
  const altLeft = async () => {
    await window.activate();
    await window.key(0x25, [0x12, 0xa4]);
  };
  await window.click('Button', 'Settings');
  await back('Read the menu');
  await altLeft();
  await turns('Read the menu');
  const last = await back('New chat');
  // In the message box, which has the keyboard now, Option and an arrow go by a word on a Mac.
  await (onMac ? window.press(last) : altLeft());
  await turns('New chat');
  await window.press(await back(first.title));
  await turns(first.title);
  await picture('gone-back');
  await window.openChat('Read the menu');
  await window.openChat('Look at the page');
  // Two presses at once are two: macOS 27 takes them for a double click on a title bar that is its own.
  const arrow = await back('Read the menu');
  const at = [arrow.x + arrow.width / 2, arrow.y + arrow.height / 2].map(Math.round);
  for (let twice = 0; twice < 2; twice++) await desktop.click(...at);
  await turns(first.title);
  await window.openChat('Read the menu');
  await turns('Read the menu');
  pass(
    'Alt ← and the arrow before the tabs go back, each to what the arrow said, and two steps by two quick presses',
  );

  // What an agent looked at its reader sees, beneath the line and whole once that is opened.
  await window.click('Button', /^Look at the page/);
  await window.click('Button', /^Work history/);
  const small = await window.find('Button', 'Open after.png, 960 × 600');
  assert(small.width > 100 && small.height > 60, `it is ${small.width} by ${small.height}`);
  await picture('looked');
  await window.click('Button', /^Viewed 2 images/);
  await window.click('Button', /^C:.*after\.png$/);
  const whole = await window.find('Button', /^Open after\.png, 960 × 600, /);
  // As wide as the chat has room, which is little in the window of a small screen.
  const room = (await window.find('Edit', 'Message')).width;
  assert(
    whole.width > 1.5 * small.width && whole.width > 0.8 * room,
    `whole it is ${whole.width} by ${whole.height}, ${small.width} wide before, with room for ${room}`,
  );
  const shape = whole.width / whole.height;
  assert(Math.abs(shape - 1.6) < 0.02, `its shape is ${shape}`);
  await picture('looked-whole');
  pass(`a picture an agent looked at shows ${small.width} pixels wide, and ${whole.width} opened`);

  // While marks move, as those of these samples do, a Mac's window answers at once: each of its frames waited for
  // the display once one had, and a click for up to eleven seconds.
  if (onMac) {
    let slowest = 0;
    // The parts stand in the list while their page is open.
    await window.settings('Look and behavior');
    for (const part of ['Sidebar', 'Messages']) {
      await window.settings(part);
      for (const end = Date.now() + 5000; Date.now() < end; await sleep(30)) {
        const asked = Date.now();
        await window.all();
        slowest = Math.max(slowest, Date.now() - asked);
      }
      await picture(`moves-in-${part.toLowerCase()}`);
    }
    assert(slowest < 3000, `the window answered after ${slowest} ms while marks moved in it`);
    pass(`the window answers within ${slowest} ms while marks move in it`);
  }

  await window.settings('This computer');
  const keeps = `Keep running in the ${onMac ? 'menu bar' : 'tray'}`;
  assert.equal((await window.find('CheckBox', keeps)).toggled, 'On');
  await picture('settings');
  pass('a chat and the settings open');

  // What gives Windows signs of use begins once that is chosen, goes on in the tray and with the next start, and ends
  // as it is turned off. Whether Windows takes them only a desktop in use tells: `cargo test --lib active -- --ignored`.
  const active = 'Show me as active in Slack and Discord';
  const signs = async (there, of) =>
    until(
      there ? 'Its signs' : 'The end of its signs',
      async () => (await desktop.threads(of)).includes('signs-of-use') === there,
    );
  if (!onMac) {
    assert.equal((await window.find('CheckBox', active)).toggled, 'Off');
    await signs(false, app);
    await window.click('CheckBox', active);
    await signs(true, app);
    await picture('active');
  }

  // Closing keeps the app running, and another launch shows it again.
  await window.click('Button', 'Close window');
  await until('The hidden window', async () => !(await window.shown()));
  assert(running(app), 'closing the window ended the app');
  pass('closing the window hides it and the app runs on');
  if (!onMac) {
    await signs(true, app);
    pass('its signs of use begin as they are chosen, and go on in the tray');
  }
  const second = await start();
  await until('The window again', window.shown);
  await until('The end of the second launch', () => !running(second));
  pass('another launch shows the window and ends');

  // Ctrl+R builds the window again, on what it showed.
  const before = await window.shown();
  await window.activate();
  await window.key(0x52, [0x11, 0xa2]);
  const again = await until('The window built again', async () => {
    const now = await window.shown();
    return now && now.window !== before.window && now;
  });
  // AppKit lists one that was closed for a while longer, which nobody sees.
  const open = async () => (await window.all()).filter(({ visible }) => visible || !onMac);
  await until('The end of the old window', async () => (await open()).length === 1);
  assert.deepEqual([again.width, again.x, again.y], [opened.width, opened.x, opened.y]);
  // On a small screen it is as high as a Mac's Dock leaves it, which each app that comes or goes changes a little.
  const taller = Math.abs(again.height - opened.height);
  assert(taller <= (onMac ? 5 : 0), `it was ${opened.height} high, and is ${again.height}`);
  await window.find('CheckBox', keeps);
  await back('Look at the page');
  await picture('built-again');
  pass(
    'Ctrl+R (⌘R on a Mac) builds the window again where it was, on what it showed, with the way back from there',
  );
  const minutes = readdirSync(join(data, 'diagnostics')).filter((name) =>
    name.endsWith('windowMinutes.json'),
  );
  assert.equal(minutes.length, 1);
  const record = JSON.parse(readFileSync(join(data, 'diagnostics', minutes[0]), 'utf8'));
  assert.equal(record.reason, 'reload');
  pass(`its last minutes are kept, ${record.samples.length} moments`);

  // Told not to stay in the tray, the app ends with its window.
  await window.activate();
  await window.press(await window.reach('CheckBox', keeps));
  await until('The choice kept', () => {
    const file = join(data, 'tray.json');
    return existsSync(file) && JSON.parse(readFileSync(file, 'utf8')).closeToTray === false;
  });
  await sleep(300);
  await picture('not-in-the-tray');
  await window.click('Button', 'Close window');
  await until('The end of the app', () => !running(app));
  pass('without the tray, closing the window ends the app');

  // The next start opens where it ended. It brings the snoozed chat back, and History has it atop the others still.
  const started = await start();
  const next = windowOf(desktop, started);
  await until('The window of the next start', next.shown);
  // Another app may be in front, and a Mac's rows show their buttons to a pointer in the front window alone.
  await next.activate();
  await next.find('Button', /^Settings, back,/);
  const tabsBefore = `${[beside[0].title, 'Settings', beside[1].title]}`;
  await until('The tabs of before', async () => `${await tabs(next)}` === tabsBefore);
  if (!onMac) {
    await signs(true, started);
    await next.press(await next.reach('CheckBox', active));
    await signs(false, started);
    pass('they begin with the next start, and end as they are turned off');
  }
  await back('Look at the page', next);
  await next.list('Chats');
  await next.find('Button', `${first.title}, Standalone, snoozed until now`);
  await next.click('TabItem', /^History/);
  await stands(next);
  await next.picture(join(qa, 'pictures', 'snoozed-before.png'));
  pass(
    'a snoozed chat is back at the next start, and stands atop History as before, as does the way back of a tab',
  );

  // Another chat stands beneath its card, which is put away with the pointer on it.
  const other = 'Plan the release';
  await next.click('Button', new RegExp(`^Move ${other}.* back to Chats$`));
  await next.click('TabItem', /^Chats/);
  const card = await next.find('Button', `${first.title}, Standalone, snoozed until now`);
  const beneath = async () => (await next.find('Button', new RegExp(`^${other}`))).y;
  const stood = await beneath();
  await next.picture(join(qa, 'pictures', 'card.png'));
  await next.click('Button', 'Leave it in History');
  const came = await beneath();
  assert(stood - came > 2 * card.height, `what is beneath came up by ${stood - came}`);
  await next.picture(join(qa, 'pictures', 'card-put-away.png'));
  // Room that was left would close as the pointer leaves the list.
  const page = await next.shown();
  const empty = [page.x + page.width * 0.6, page.y + page.height * 0.9].map(Math.round);
  await desktop.click(...empty);
  await sleep(1000);
  assert.equal(await beneath(), came, 'room was left where its card stood');
  pass(`the list closes up as a card is put away, by ${stood - came} pixels at once`);

  // The other chat has nothing new, and stays on Now all the same: opened from there too, until it is moved to
  // History, which its reader takes back without leaving the page.
  const kept = () => next.find('Group', 'Read');
  const cards = async (name) => {
    const left = (await kept()).x;
    return (await next.parts('Button', name)).filter(({ x, width }) => width && x >= left);
  };
  const pressed = async (name) =>
    next.press(await until(`${name}`, async () => (await cards(name))[0]));
  await next.click('Button', /^Now, /);
  await next.picture(join(qa, 'pictures', 'now.png'));
  await pressed(new RegExp(`^${other}`));
  await next.find('Button', 'More');
  await next.click('Button', /^Now, /);
  await pressed(new RegExp(`^Move ${other}.* to history$`));
  await until('Now without it', async () => !(await next.parts('Group', 'Read')).length);
  await next.find('Group', 'Finished');
  await next.picture(join(qa, 'pictures', 'now-moved.png'));
  await next.click('Button', 'Undo');
  await kept();
  assert.equal((await cards(new RegExp(`^${other}`))).length, 1);
  await next.picture(join(qa, 'pictures', 'now-back.png'));
  pass(
    'a chat with nothing new stays on Now until it is moved to History, and Undo brings it back there',
  );
} finally {
  close();
  await leaveHome(home);
}
