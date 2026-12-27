// Native check of the 2.0 window's drafts on every device (docs/MIGRATION-2.0.md, ticket 9): the real
// app on a Windows desktop of its own (native-app.mjs) and 1.x's page, signed in as a phone, share a
// workspace through the relay itself, started here. What either writes, attaches, changes at the
// same moment as the other, takes away or empties is on both, through an end of the app too.
//
//   npm run build
//   node scripts/native-drafts-smoke.mjs [--built] [--keep]   Builds the app first; --keep leaves the home.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { chromium } from '@playwright/test';

if (process.platform !== 'win32') throw new Error('This check needs Windows.');
process.env.NATIVE_QA ??= 'composer';
const {
  build,
  freshHome,
  identifier,
  leaveHome,
  pass,
  running,
  seedChats,
  sleep,
  stage,
  until,
  windowOf,
} = await import('./native-app.mjs');
const { createRelay } = await import('../relay/server.ts');
const { writePng } = await import('../native/pictures/png.mjs');
const qa = resolve(import.meta.dirname, '../artifacts/native-drafts-qa');
const page = resolve(import.meta.dirname, '../build');
assert(existsSync(join(page, 'index.html')), 'Run npm run build first: the phone opens that page.');
/** Keys by their virtual codes. */
const [CONTROL, END, DELETE, A] = [0x11, 0x23, 0x2e, 0x41];

/** Keeps the app's pairing where it looks for it (relay/credentials.rs), or takes it away. */
function pairing(target, pairing) {
  const script = `
$asked = [Console]::In.ReadToEnd() | ConvertFrom-Json
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Kept {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Credential {
    public uint Flags, Type; public string Target, Comment; public long Written; public uint Size;
    public IntPtr Blob; public uint Persist, Count; public IntPtr Attributes; public string Alias, User;
  }
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredWriteW(ref Credential credential, uint flags);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
  public static extern bool CredDeleteW(string target, uint type, uint flags);
  public static void Save(string target, string secret) {
    byte[] bytes = System.Text.Encoding.UTF8.GetBytes(secret);
    IntPtr blob = Marshal.AllocHGlobal(bytes.Length);
    Marshal.Copy(bytes, 0, blob, bytes.Length);
    // Type 1 is a program's own, and Persist 1 ends it with the user's session at the latest.
    Credential kept = new Credential {
      Type = 1, Target = target, User = "Agent Studio relay", Blob = blob,
      Size = (uint)bytes.Length, Persist = 1
    };
    if (!CredWriteW(ref kept, 0)) throw new System.ComponentModel.Win32Exception();
  }
}
'@
if ($asked.secret) { [Kept]::Save($asked.target, $asked.secret) }
else { [void][Kept]::CredDeleteW($asked.target, 1, 0) }`;
  const shell = join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe');
  const input = JSON.stringify({ target, secret: pairing && JSON.stringify(pairing) });
  execFileSync(shell, ['-NoProfile', '-NonInteractive', '-Command', script], {
    input,
    windowsHide: true,
  });
}

if (!process.argv.includes('--built')) build();
const { home, data } = freshHome(qa);
const [first] = seedChats(data, 4);
// The app ends with its window.
writeFileSync(join(data, 'tray.json'), JSON.stringify({ closeToTray: false }));
const { desktop, start, close } = stage(home);
const read = (file, otherwise) =>
  existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : otherwise;
const saved = () => read(join(data, 'drafts.json'), { drafts: [] }).drafts;

const store = join(home, 'relay');
mkdirSync(store, { recursive: true });
const token = crypto.randomUUID() + crypto.randomUUID();
const relay = createRelay({ token, directory: store, webDirectory: page });
await new Promise((listening) => relay.listen(0, '127.0.0.1', listening));
const url = `http://127.0.0.1:${relay.address().port}`;
/** The drafts the relay holds, which are those of every device. */
const shared = () =>
  read(join(store, 'drafts.json'), { drafts: [] }).drafts.map(({ entry }) => entry);

/** The app, started again, with its window in front. */
async function open() {
  const app = await start();
  const window = windowOf(desktop, app);
  await until('The window', window.shown);
  await window.activate();
  // No agent is installed here, which a notice above the message says once the app has looked. It moves
  // the message down, so that a press aimed at it before that lands beside it.
  await window.find('Button', 'Set up');
  const written = async () => (await window.find('Edit', 'Message')).value.replaceAll('\r', '');
  return {
    ...window,
    written,
    /** Its message, once it is `text`. */
    holds: async (text) => {
      let held;
      const same = async () => (held = await written()) === text;
      await until(`“${text}” in the message`, same).catch((error) =>
        assert.equal(held, text, error.message),
      );
    },
    /** The images attached to it, once they are these. */
    shows: (...names) =>
      until(`${names.join(', ') || 'no image'} in the window`, async () => {
        const tiles = await window.parts('Button', /^Open /);
        return tiles.map(({ name }) => name.slice('Open '.length)).join() === names.join();
      }),
    end: async () => {
      await window.click('Button', 'Close window');
      await until('The end of the app', () => !running(app));
    },
    picture: (name) => window.picture(join(qa, 'pictures', `${name}.png`)),
  };
}

/** A picture of noise, attached in the phone's composer. */
const attachNoise = async ({ name, width, height }) => {
  const canvas = Object.assign(document.createElement('canvas'), { width, height });
  const context = canvas.getContext('2d');
  const pixels = context.createImageData(width, height);
  crypto.getRandomValues(pixels.data.subarray(0, 65_536));
  for (let at = 3; at < pixels.data.length; at += 4) pixels.data[at] = 255;
  context.putImageData(pixels, 0, 0);
  const blob = await new Promise((done) => canvas.toBlob(done, 'image/png'));
  const files = new DataTransfer();
  files.items.add(new File([blob], name, { type: 'image/png' }));
  const input = document.querySelector('[aria-label="Image files"]');
  input.files = files.files;
  input.dispatchEvent(new Event('change', { bubbles: true }));
};

let app, browser, phone, target;
const errors = [];
try {
  // Written before this computer knows of any relay, one with an image in the app's own store.
  app = await open();
  await app.click('Edit', 'Message');
  await app.type('An idea for a new chat');
  await app.openChat(first.title);
  await app.holds('');
  await app.click('Edit', 'Message');
  await app.type('Unsent reply');
  await app.holds('Unsent reply');
  await until('Both drafts on the disk', () => saved().length === 2);
  await app.end();
  const [width, height] = [120, 60];
  const pixels = Buffer.alloc(width * height * 4, 255);
  for (let at = 0; at < pixels.length; at += 4) pixels.set([200, 120, 60], at);
  const png = writePng({ width, height, data: pixels });
  const hash = createHash('sha256').update(png).digest('hex');
  mkdirSync(join(data, 'images'), { recursive: true });
  writeFileSync(join(data, 'images', hash), png);
  const file = read(join(data, 'drafts.json'));
  const idea = file.drafts.find(({ text }) => text.startsWith('An idea'));
  const image = { id: crypto.randomUUID(), name: 'idea.png', mediaType: 'image/png', hash };
  idea.images = [{ ...image, bytes: png.length }];
  writeFileSync(join(data, 'drafts.json'), JSON.stringify(file));

  // Paired, everything written before goes to the relay, each image ahead of the draft it is in.
  target = `${identifier}/relay/${read(join(data, 'installation.json')).id}`;
  pairing(target, { url: `${url}/`, token });
  app = await open();
  const named = () => shared().some(({ images }) => images?.[0]?.hash === hash);
  await until('The drafts on the relay', () => shared().length === 2 && named());
  assert.deepEqual(readFileSync(join(store, 'images', hash)), png);
  pass('what was written before the pairing goes to the relay, with its image');

  browser = await chromium.launch({ channel: 'msedge' });
  phone = await browser.newPage({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  phone.on('pageerror', (error) => errors.push(error.message));
  await phone.goto(url);
  await phone.getByLabel('Workspace key', { exact: true }).fill(token);
  await phone.getByRole('button', { name: 'Sign in', exact: true }).click();
  const message = phone.getByLabel('Message', { exact: true });
  const drawer = () =>
    phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
  const openOnPhone = async (title) => {
    await drawer();
    const rows = phone.locator('.scratch-item:visible, .conversation-item:visible');
    const row = rows.filter({ hasText: title });
    await phone.getByRole('tab', { name: /^Active/ }).click();
    if (!(await row.count())) await phone.getByRole('tab', { name: /^History/ }).click();
    await row.click();
  };
  const phoneHolds = (text) =>
    until(`“${text}” on the phone`, async () => (await message.inputValue()) === text);
  const phoneShows = (...expected) =>
    until(`${JSON.stringify(expected)} on the phone`, async () => {
      const images = phone.getByLabel('Attached images').getByRole('img');
      const shown = await images.evaluateAll((all) => all.map((i) => [i.alt, i.naturalWidth]));
      return JSON.stringify(shown) === JSON.stringify(expected);
    });
  await openOnPhone('An idea for a new chat');
  await phoneHolds('An idea for a new chat');
  await phoneShows(['idea.png', width]);
  await openOnPhone(first.title);
  await phoneHolds('Unsent reply');
  pass('1.x’s page shows what the window wrote');

  // Written there, it shows here, and the other way round.
  await app.openChat(first.title);
  await app.holds('Unsent reply');
  await message.fill('Unsent reply, gone on with on the phone');
  await app.holds('Unsent reply, gone on with on the phone');
  await app.click('Edit', 'Message');
  await app.key(END, [CONTROL]);
  await app.type(' and at the desk');
  await phoneHolds('Unsent reply, gone on with on the phone and at the desk');
  pass('text goes on from device to device');

  await phone.evaluate(attachNoise, { name: 'phone.png', width: 320, height: 200 });
  await app.shows('phone.png');
  await app.picture('from-the-phone');
  pass('a photo attached on the phone shows in the window');

  // Written on both before either heard of the other, both texts stay, in the same order on both.
  const before = await message.inputValue();
  const texts = [`Phone first. ${before}`, `${before}. Desk last.`];
  await Promise.all([message.fill(texts[0]), app.type('. Desk last.')]);
  const orders = [texts.join('\n\n'), texts.toReversed().join('\n\n')];
  await until('Both texts on both', async () => {
    const [desk, there] = [await app.written(), await message.inputValue()];
    return desk === there && orders.includes(desk);
  });
  pass('what two devices write at once is kept whole on both');

  await phone.getByRole('button', { name: 'Remove phone.png' }).click();
  await app.shows();
  pass('an image taken away there leaves the window');

  // What the phone writes while the app is closed shows once it opens again.
  await app.end();
  await message.fill('Written while the desk was away');
  await phone.evaluate(attachNoise, { name: 'away.png', width: 200, height: 320 });
  const away = ({ text, images }) => text?.startsWith('Written while') && images?.length === 1;
  await until('The edit on the relay', () => shared().some(away));
  app = await open();
  await app.openChat(first.title);
  await app.holds('Written while the desk was away');
  await app.shows('away.png');
  pass('the app opens again with what the phone wrote and attached');

  // Emptied here and discarded there, nothing is left of either on any device.
  await app.click('Button', 'Take out away.png');
  await app.click('Edit', 'Message');
  await app.key(A, [CONTROL]);
  await app.key(DELETE);
  await phoneHolds('');
  await phoneShows();
  await drawer();
  await phone.getByRole('tab', { name: /^Active/ }).click();
  await phone.getByRole('button', { name: 'Discard draft: An idea for a new chat' }).click();
  await until('The relay to hold none', () =>
    shared().every(({ cleared, images }) => cleared && !images?.length),
  );
  await until('The window to hold none', () => saved().length === 0);
  await app.end();
  assert.deepEqual(saved(), []);
  assert.deepEqual(errors, []);
  pass('what is emptied on one device is gone from all');
  assert.equal(readdirSync(data).filter((name) => /drafts-unreadable/.test(name)).length, 0);
  await sleep(300);
} catch (error) {
  await phone?.screenshot({ path: join(qa, 'pictures/failed-phone.png') }).catch(() => {});
  await app?.picture('failed').catch(() => {});
  throw error;
} finally {
  await browser?.close().catch(() => {});
  close();
  relay.closeAllConnections();
  relay.close();
  if (target) pairing(target);
  await leaveHome(home);
}
process.exit(0);
