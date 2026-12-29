// Native check of the 2.0 composer (docs/MIGRATION-2.0.md, ticket 9): the real app on a Windows
// desktop of its own and in a home of its own (native-app.mjs), written in with real keys. What is
// written stays in its chat, through a page and the end of the app a moment after the last letter;
// commands and templates are used by the keyboard; and a draft's image is read from the app's store.
// It leaves the clipboard alone, which that desktop shares with the user's.
//
//   node scripts/native-composer-smoke.mjs [--built] [--keep]   Builds first; --keep leaves the home.
//
// On a Mac its window shows on the screen for this minute (mac-desktop.mjs), and nobody should use it then.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

process.env.NATIVE_QA ??= 'composer';
const native = await import('./native-app.mjs');
const { build, freshHome, leaveHome, onMac, pass, running } = native;
const { seedChats, sleep, stage, until, windowOf } = native;
if (process.platform !== 'win32' && !onMac) throw new Error('This check needs Windows or a Mac.');
const { writePng } = await import('../native/pictures/png.mjs');
const qa = resolve(import.meta.dirname, '../artifacts/native-composer-qa');
/** Keys by their virtual codes. */
const [TAB, ENTER, SHIFT, ESCAPE, END, DOWN] = [0x09, 0x0d, 0x10, 0x1b, 0x23, 0x28];

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);
const [first, second] = seedChats(data, 4);
// The app ends with its window.
writeFileSync(join(data, 'tray.json'), JSON.stringify({ closeToTray: false }));
const { desktop, start, close } = stage(home);
const drafts = () => {
  const file = join(data, 'drafts.json');
  return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')).drafts : [];
};

/** The app, started again, with its window in front. */
async function open() {
  const app = await start();
  const window = windowOf(desktop, app);
  await until('The window', window.shown);
  await window.activate();
  // No agent is installed here, which a notice above the message says once the app has looked. It moves
  // the message down, so that a press aimed at it before that lands beside it.
  await window.find('Button', 'Set up');
  const field = () => window.find('Edit', 'Message');
  return {
    ...window,
    app,
    field,
    /** What is written in the message, once it is that. */
    holds: async (text) => {
      let held;
      await until(`“${text}” in the message`, async () => {
        held = (await field()).value.replaceAll('\r', '');
        return held === text;
      }).catch((error) => assert.equal(held, text, error.message));
    },
    picture: (name) => window.picture(join(qa, 'pictures', `${name}.png`)),
  };
}

let app;
try {
  app = await open();
  await app.click('Edit', 'Message');
  await app.type('First idea');
  await app.key(ENTER, [SHIFT]);
  await app.type('with its details');
  await app.holds('First idea\nwith its details');
  pass('letters and lines are written as they are typed');

  // Each chat keeps its own, wherever its user goes.
  await app.openChat(first.title);
  await app.holds('');
  await app.click('Edit', 'Message');
  await app.type('Unsent reply');
  await app.openChat(second.title);
  await app.holds('');
  await app.click('Button', 'Settings');
  await app.openChat(first.title);
  await app.holds('Unsent reply');
  await until('Both drafts on the disk', () => drafts().length === 2);
  pass('each chat keeps what is written in it');

  // Commands by the keyboard: the list opens, its option is chosen, and the picker it names opens.
  await app.openChat(second.title);
  await app.click('Edit', 'Message');
  await app.type('/mod');
  // An option of a list is a text to macOS (AccessKit).
  await app.find(onMac ? 'Text' : 'ListItem', /^\/model/);
  await app.picture('commands');
  await app.key(TAB);
  await app.find('RadioButton', 'CLI default');
  await app.holds('');
  await app.key(ESCAPE);
  pass('a command is chosen from its list');

  // A template, written and filled in without a pointer but for the first press.
  await app.click('Button', 'Templates');
  await app.click('Button', 'New template');
  await app.type('Explain');
  await app.key(TAB);
  await app.type('Explain {{topic}} to me.');
  await app.picture('template');
  await app.click('Button', 'Save');
  await app.click('Button', 'Explain');
  await app.type('the relay');
  await app.click('Button', 'Into the message');
  await app.holds('Explain the relay to me.');
  await app.type(' Briefly.');
  await app.holds('Explain the relay to me. Briefly.');
  pass('a template goes into the message, which has the keyboard');

  // The app ends a moment after the last letter, and nothing of it is lost.
  await app.key(END);
  await app.type(' And');
  await app.click('Button', 'Close window');
  await until('The end of the app', () => !running(app.app));
  const kept = drafts().map(({ text }) => text);
  assert(kept.includes('Explain the relay to me. Briefly. And'), kept.join(' | '));
  assert(kept.includes('First idea\nwith its details') && kept.includes('Unsent reply'));
  pass('what was typed a moment before the app ended is kept');

  // An image one of them names, kept in the app's store by the hash of its bytes.
  const [width, height] = [120, 60];
  const pixels = Buffer.alloc(width * height * 4, 255);
  for (let at = 0; at < pixels.length; at += 4) pixels.set([200, 120, 60], at);
  const png = writePng({ width, height, data: pixels });
  const hash = createHash('sha256').update(png).digest('hex');
  mkdirSync(join(data, 'images'), { recursive: true });
  writeFileSync(join(data, 'images', hash), png);
  const file = JSON.parse(readFileSync(join(data, 'drafts.json'), 'utf8'));
  const idea = file.drafts.find(({ text }) => text.startsWith('First idea'));
  const image = { id: crypto.randomUUID(), name: 'idea.png', mediaType: 'image/png', hash };
  idea.images = [{ ...image, bytes: png.length }];
  idea.updatedAt = Date.now();
  writeFileSync(join(data, 'drafts.json'), JSON.stringify(file));

  app = await open();
  await app.holds('First idea\nwith its details');
  await app.find('Button', 'Open idea.png');
  await app.picture('back');
  pass('the app goes on with the new chat written last, its image with it');
  await app.openChat(second.title);
  await app.holds('Explain the relay to me. Briefly. And');
  await app.openChat(first.title);
  await app.holds('Unsent reply');
  pass('and every chat with its own');
  await sleep(300);
} catch (error) {
  await app?.picture('failed').catch(() => {});
  throw error;
} finally {
  close();
  await leaveHome(home);
}
process.exit(0);
