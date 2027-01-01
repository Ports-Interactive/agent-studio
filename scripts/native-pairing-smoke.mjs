// Native check that 2.0 keeps its relay: the real app (native-app.mjs) joins a relay started here by
// hand, ends, and is on that relay again at its next start without being asked for the key. Once it has
// left the relay, a start finds none.
//
//   node scripts/native-pairing-smoke.mjs [--built] [--keep]   Builds the app first; --keep leaves the home.
//
// On a Mac its window shows on the screen for this minute (mac-desktop.mjs), and nobody should use it then.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

process.env.NATIVE_QA ??= 'pairing';
const {
  build,
  forgetPairing,
  freshHome,
  joinRelay,
  leaveHome,
  onMac,
  ownRelay,
  ownSecrets,
  pass,
  running,
  seedChats,
  sleep,
  stage,
  until,
  windowOf,
} = await import('./native-app.mjs');
if (process.platform !== 'win32' && !onMac) throw new Error('This check needs Windows or a Mac.');
const qa = resolve(import.meta.dirname, '../artifacts/native-pairing-qa');

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);
ownSecrets(home);
seedChats(data, 3);
// The app ends with its window.
writeFileSync(join(data, 'tray.json'), JSON.stringify({ closeToTray: false }));
const { desktop, start, close } = stage(home);
const relay = await ownRelay(home);

/** The app, started again. */
async function open() {
  const app = await start();
  const window = windowOf(desktop, app);
  await until('The window', window.shown);
  await window.activate();
  // It comes to a new chat, which says that no agent is set up here, or to Settings, where it was left.
  await window.find('Button', /^(Set up|Sync and data)$/);
  return {
    ...window,
    picture: (name) => window.picture(join(qa, 'pictures', `${name}.png`)),
    end: async () => {
      await window.click('Button', 'Close window');
      await until('The end of the app', () => !running(app));
    },
  };
}

let window;
try {
  window = await open();
  await joinRelay(window, relay);
  await window.picture('joined');
  await window.end();

  let answered = relay.answered();
  window = await open();
  await window.settings('Sync and data');
  await window.find('Button', 'Disconnect');
  await until('A request of the app started again', () => relay.answered() > answered);
  await window.picture('there-at-the-next-start');
  pass('joined by hand, the app is on its relay again at its next start');

  await window.click('Button', 'Disconnect');
  await window.click('Button', 'Stop syncing');
  await window.find('Button', 'Set up');
  await window.end();
  answered = relay.answered();
  window = await open();
  await window.settings('Sync and data');
  await window.find('Button', 'Set up');
  // It would have been found again by then.
  await sleep(5_000);
  assert.equal((await window.parts('Button', 'Disconnect')).length, 0);
  assert.equal(relay.answered(), answered, 'the relay heard of it still');
  await window.picture('none-once-left');
  pass('once it left the relay, the app finds none at its next start');
  await window.end();
} catch (error) {
  await window?.picture('failed').catch(() => {});
  throw error;
} finally {
  close();
  relay.close();
  forgetPairing(data);
  await leaveHome(home);
}
process.exit();
