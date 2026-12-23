// Native check of the 2.0 window (docs/MIGRATION-2.0.md, ticket 2): a build of native/ with a QA
// identity runs on a Windows desktop of its own and in a home of its own (native-app.mjs). It opens
// on seeded chats, shows one, hides in the tray as its window closes, comes back for a second
// launch, builds its window again, and ends once told not to stay in the tray.
//
//   node scripts/native-window-smoke.mjs [--keep]   Builds first; --keep leaves the home and pictures.
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import {
  build,
  freshHome,
  pass,
  running,
  seedChats,
  sleep,
  stage,
  until,
  windowOf,
} from './native-app.mjs';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
const qa = resolve(import.meta.dirname, '../artifacts/native-window-qa');

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);
const [first] = seedChats(data, 60);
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

  await window.press(row);
  await picture('chat');
  await window.click('Button', 'Settings');
  const keeps = /^Keep running in the system tray/;
  assert.equal((await window.find('CheckBox', keeps)).toggled, 'On');
  await picture('settings');
  pass('a chat and the settings open');

  // Closing keeps the app running, and another launch shows it again.
  await window.click('Button', 'Close window');
  await until('The hidden window', async () => !(await window.shown()));
  assert(running(app), 'closing the window ended the app');
  pass('closing the window hides it and the app runs on');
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
  await until('The end of the old window', async () => (await window.all()).length === 1);
  assert.deepEqual(
    [again.width, again.height, again.x, again.y],
    [opened.width, opened.height, opened.x, opened.y],
  );
  await window.find('CheckBox', keeps);
  await picture('built-again');
  pass('Ctrl+R builds the window again where it was, on what it showed');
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
} finally {
  close();
  if (!process.argv.includes('--keep'))
    try {
      rmSync(home, { recursive: true, force: true });
    } catch {
      // What still ends holds it a while. The next check begins by removing it.
    }
}
