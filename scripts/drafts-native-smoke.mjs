// Opt-in check, in a real build, of unsent drafts and the images attached to them across a
// title-bar close and a relaunch (src/lib/drafts.ts, src-tauri/core/src/drafts.rs and
// chat_images.rs): what was typed and attached right before closing comes back, the image store's
// sweep takes only images no draft names, and nothing of a draft reaches the workspace. Then, once
// the app is paired with a relay, a browser signed in to it as a phone shows the same drafts with
// their images, and what either changes shows on the other (src/lib/draft-exchange.ts).
//
//   npm run build
//   CARGO_TARGET_DIR=<scratch> npx tauri build --debug --no-bundle --config scripts/native-drafts.tauri.json
//   node scripts/drafts-native-smoke.mjs <that agent-studio.exe>
//
// Everything is its own: a relay started here, a desktop that never shows (hidden-desktop.mjs) and
// a home folder that holds the app's data and goes with the run, no CLI and no WSL distribution, so
// it runs no agent and signs in nowhere. DRAFTS_QA_KEEP=1 leaves that home folder.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm, utimes, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium } from '@playwright/test';
import { createRelay } from '../relay/server.ts';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';
import { savedWorkspace } from './saved-files.mjs';

const identifier = 'com.vinicius.agentstudio.drafts-qa';
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const output = resolve('artifacts/drafts');
const chatTitle = 'Drafts QA chat';
const nonce = crypto.randomUUID().slice(0, 8);
const chatDraft = `Drafts QA reply draft ${nonce}`;
const newChatDraft = `Drafts QA new chat draft ${nonce}`;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const started = Date.now();
const log = (text) => console.log(`[${((Date.now() - started) / 1000).toFixed(1)}s] ${text}`);
async function until(what, check, ms = 60_000) {
  for (const deadline = Date.now() + ms; ; await sleep(100)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

// The app's own home, as relay-sync-native-smoke.mjs makes it.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-drafts-')));
const at = (...path) => join(root, ...path);
const local = at('home/AppData/Local');
const data = join(local, identifier);
for (const folder of ['app', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(data, { recursive: true });
await mkdir(output, { recursive: true });
await copyFile(built, at('app/agent-studio.exe'));
await copyFile(process.execPath, at('app/wsl.exe'));
writeFileSync(join(data, 'tray.json'), JSON.stringify({ closeToTray: false }));
writeFileSync(
  join(data, 'cli-updates.json'),
  JSON.stringify({ claude: false, codex: false, gemini: false }),
);
const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [join(system, 'System32'), system].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    '--remote-debugging-port=0 --disable-gpu --disable-features=CalculateNativeWinOcclusion',
});

// The relay, which also serves the page the phone opens.
await mkdir(at('relay'), { recursive: true });
const token = crypto.randomUUID() + crypto.randomUUID();
const relay = createRelay({ token, directory: at('relay'), webDirectory: resolve('build') });
await new Promise((listening) => relay.listen(0, '127.0.0.1', listening));
const url = `http://127.0.0.1:${relay.address().port}`;
let browser;

const desktop = hiddenDesktop(env);
const portFile = join(data, 'EBWebView/DevToolsActivePort');
const errors = [];
let running;
const ready = (page) =>
  page.waitFor(() => document.querySelector('.template-button')?.disabled === false);
/** Starts the app and waits for its workspace. */
async function open() {
  await rm(portFile, { force: true });
  running = await desktop.start(at('app/agent-studio.exe'), root);
  const port = await until(
    'the debugging port',
    () => existsSync(portFile) && readFileSync(portFile, 'utf8').split('\n')[0],
  );
  const page = await until('the page', () =>
    nativePage(port, 'http://tauri.localhost/').catch(() => undefined),
  );
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  await ready(page);
  return page;
}
/** Closes the window from its title bar, which ends the app once its drafts are saved. */
async function close(page) {
  errors.push(...page.errors);
  const asked = Date.now();
  await page.button('Close window');
  page.close();
  await until('the app to end', () => {
    try {
      process.kill(running, 0);
      return false;
    } catch {
      return true;
    }
  });
  return Date.now() - asked;
}
const fill = (page, value) =>
  page.evaluate((value) => {
    const input = document.querySelector('[aria-label="Message"]');
    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  }, value);
/** Attaches a picture of noise, megabytes as a PNG, chosen as a file or pasted, in a page. */
const attachNoise = async ({ name, pasted, width, height }) => {
  const canvas = Object.assign(document.createElement('canvas'), { width, height });
  const context = canvas.getContext('2d');
  const pixels = context.createImageData(width, height);
  for (let at = 0; at < pixels.data.length; at += 65_536)
    crypto.getRandomValues(pixels.data.subarray(at, at + 65_536));
  for (let at = 3; at < pixels.data.length; at += 4) pixels.data[at] = 255;
  context.putImageData(pixels, 0, 0);
  const blob = await new Promise((done) => canvas.toBlob(done, 'image/png'));
  const clipboardData = new DataTransfer();
  clipboardData.items.add(new File([blob], name, { type: 'image/png' }));
  if (pasted)
    document
      .querySelector('[aria-label="Message"]')
      .dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true }));
  else {
    const input = document.querySelector('[aria-label="Image files"]');
    input.files = clipboardData.files;
    input.dispatchEvent(new Event('change', { bubbles: true }));
  }
  return blob.size;
};
const attach = (page, name, pasted, width, height) =>
  page.evaluate(attachNoise, { name, pasted, width, height });
/** The image drawn in the composer, and where its bytes came from. */
const attached = async (page, name) => {
  await page.waitFor(
    (name) =>
      document.querySelector(`[aria-label="Attached images"] img[alt="${name}"]`)?.naturalWidth > 0,
    name,
  );
  return page.evaluate((name) => {
    const images = [...document.querySelectorAll('[aria-label="Attached images"] img')];
    const { src, naturalWidth } = images.find((img) => img.alt === name);
    return { src, naturalWidth, count: images.length };
  }, name);
};
const openRow = async (page, title, scratch = false) => {
  await page.evaluate(
    (title, scratch) => {
      const history = document.querySelector('#conversation-tab-history');
      if (!scratch) history?.click();
      else document.querySelector('#conversation-tab-active')?.click();
    },
    title,
    scratch,
  );
  const row = scratch ? '.scratch-item' : '.conversation-item';
  await page.waitFor(
    (row, title) =>
      [...document.querySelectorAll(row)].some((item) => item.textContent.trim() === title),
    row,
    title,
  );
  await page.evaluate(
    (row, title) =>
      [...document.querySelectorAll(row)].find((item) => item.textContent.trim() === title).click(),
    row,
    title,
  );
};
const value = (page, text) =>
  page.waitFor((text) => document.querySelector('[aria-label="Message"]')?.value === text, text);
async function picture(page, name) {
  const shot = await page.cdp('Page.captureScreenshot', { format: 'png' });
  await writeFile(join(output, name), Buffer.from(shot.data, 'base64'));
}
const savedDrafts = () => JSON.parse(readFileSync(join(data, 'drafts.json'), 'utf8')).drafts;
const keptFile = (hash) => join(data, 'images', hash);

const report = { checkedAt: new Date().toISOString(), identifier };
let page, failure;
try {
  page = await open();
  log('started');
  // A saved chat without a provider request: seed it, then reload so the app loads it.
  for (let attempt = 0; ; attempt++) {
    const current = await page.invoke('load_workspace');
    if (!current.conversations.some((c) => c.title === chatTitle)) {
      const now = new Date().toISOString();
      const message = (role, text) => ({
        id: crypto.randomUUID(),
        role,
        status: 'complete',
        createdAt: now,
        blocks: [{ type: 'markdown', text }],
      });
      current.conversations.push({
        id: crypto.randomUUID(),
        title: chatTitle,
        settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
        createdAt: now,
        updatedAt: now,
        messages: [
          message('user', 'Seeded question.'),
          message('assistant', 'Seeded answer. No provider was asked.'),
        ],
      });
      await page.invoke('save_workspace', { workspace: current });
    }
    await page.evaluate(() => (window.draftsQaReload = true));
    await page.cdp('Page.reload');
    await page.waitFor(() => !window.draftsQaReload && !!window.__TAURI_INTERNALS__?.invoke);
    await ready(page);
    const shown = await page.evaluate(
      (title) =>
        [...document.querySelectorAll('.conversation-item')].some(
          (row) => row.textContent.trim() === title,
        ) || document.body.innerText.includes(title),
      chatTitle,
    );
    const saved = (await page.invoke('load_workspace')).conversations;
    if (shown || saved.some((c) => c.title === chatTitle)) break;
    assert(attempt < 3, 'The seeded chat did not load.');
  }

  // The startup composer is a new chat: text and a pasted image. Then one of an image alone, and
  // the saved chat's reply, whose image is chosen right before the window closes.
  const sizes = {};
  await fill(page, newChatDraft);
  sizes.pasted = await attach(page, 'pasted.png', true, 900, 600);
  assert.equal((await attached(page, 'pasted.png')).naturalWidth, 900);
  await page.button('New conversation');
  await value(page, '');
  sizes.alone = await attach(page, 'alone.png', false, 640, 480);
  await attached(page, 'alone.png');
  await page.waitFor(() =>
    [...document.querySelectorAll('.scratch-item')].some(
      (row) => row.textContent.trim() === 'Image conversation',
    ),
  );
  await openRow(page, chatTitle);
  await page.waitFor(
    (title) => document.querySelector('.page-title')?.textContent === title,
    chatTitle,
  );
  await fill(page, chatDraft);
  sizes.chosen = await attach(page, 'chosen.png', false, 1600, 1000);
  await attached(page, 'chosen.png');
  report.closedAfterMs = await close(page);
  report.sizes = sizes;
  log(`closed ${report.closedAfterMs} ms after the last image showed (${sizes.chosen} bytes)`);

  // The saved drafts name every image, whose bytes are whole in the image store, and the workspace
  // holds nothing of them.
  const drafts = savedDrafts();
  const imagesOf = (text) =>
    drafts
      .filter((draft) => draft.text === text)
      .flatMap((draft) => draft.images ?? [])
      .map((image) => image.name);
  assert.deepEqual(imagesOf(chatDraft), ['chosen.png']);
  assert.deepEqual(imagesOf(newChatDraft), ['pasted.png']);
  assert.deepEqual(imagesOf(''), ['alone.png']);
  assert.equal(drafts.length, 3);
  assert(drafts.find((draft) => draft.text === chatDraft).key.startsWith('chat:'));
  const scratch = drafts.find((draft) => draft.text === newChatDraft);
  assert(scratch.key.startsWith('scratch:'));
  assert.equal(typeof scratch.scratch?.computerId, 'string');
  const images = drafts.flatMap((draft) => draft.images);
  for (const image of images) {
    const bytes = readFileSync(keptFile(image.hash));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), image.hash);
    assert.equal(bytes.length, image.bytes);
    assert.equal(bytes.length, sizes[image.name.replace('.png', '')]);
  }
  const workspace = JSON.stringify(savedWorkspace(data));
  assert(!workspace.includes(nonce), 'Drafts must stay out of the portable workspace.');
  for (const { hash } of images) assert(!workspace.includes(hash));
  log('the drafts name their images, kept whole, and the workspace neither');

  // Hours later: the sweep thirty seconds after the start takes an image nothing names any more,
  // and only that one.
  const forgotten = Buffer.concat([readFileSync(keptFile(images[0].hash)), Buffer.from('gone')]);
  const orphan = createHash('sha256').update(forgotten).digest('hex');
  writeFileSync(keptFile(orphan), forgotten);
  const hoursAgo = new Date(Date.now() - 3 * 60 * 60 * 1000);
  for (const name of readdirSync(join(data, 'images')))
    await utimes(keptFile(name), hoursAgo, hoursAgo);

  page = await open();
  log('started again');
  // The relaunch continues the new chat edited last, with its image read from the image store.
  await page.waitFor(
    () =>
      document.querySelector('.scratch-item[aria-current="page"]')?.textContent.trim() ===
      'Image conversation',
  );
  await value(page, '');
  const hashOf = (name) => images.find((image) => image.name === name).hash;
  const back = async (name, width) => {
    const image = await attached(page, name);
    assert.equal(image.naturalWidth, width);
    assert.equal(image.count, 1);
    assert(image.src.endsWith(`/${hashOf(name)}`), image.src);
  };
  await back('alone.png', 640);
  await picture(page, 'native-scratch.png');
  await openRow(page, newChatDraft, true);
  await value(page, newChatDraft);
  await back('pasted.png', 900);
  await openRow(page, chatTitle);
  await value(page, chatDraft);
  await back('chosen.png', 1600);
  await picture(page, 'native-restored.png');
  log('every draft is back with its image');
  await until('the sweep of the image store', () => !existsSync(keptFile(orphan)), 120_000);
  for (const { name, hash } of images) assert(existsSync(keptFile(hash)), `${name} was swept`);
  report.sweptOnlyTheUnnamed = true;
  log('the sweep took the image nothing names, and left the drafts’ own');
  // Sending reads the bytes back through the app and keeps them again, which renews their age.
  const again = await page.evaluate(async (hash) => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const bytes = await invoke('read_chat_image', { hash });
    return invoke('store_chat_image', new Uint8Array(bytes));
  }, hashOf('chosen.png'));
  assert.equal(again.hash, hashOf('chosen.png'));

  // Paired as the user pairs, in Connections, the drafts written before go to the relay.
  await page.button('Connections');
  await page.waitFor(() =>
    [...document.querySelectorAll('button')].some((b) => b.innerText.trim() === 'Set up sync'),
  );
  await page.button('Set up sync');
  await page.evaluate(
    (url, token) => {
      const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      for (const [label, value] of [
        ['Relay URL', url],
        ['Relay pairing key', token],
      ]) {
        const input = document.querySelector(`input[aria-label="${label}"]`);
        set.call(input, value);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      }
    },
    url,
    token,
  );
  await page.button('Pair & sync');
  await page.waitFor(() => /Synced /.test(document.body.innerText));
  await page.button('Close').catch(() => {});
  await openRow(page, chatTitle);
  await back('chosen.png', 1600);
  log('paired with a relay');

  // A phone signed in to the same workspace shows every draft, read from the relay.
  browser = await chromium.launch({ channel: 'msedge' });
  const phone = await browser.newPage({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  phone.on('pageerror', (error) => errors.push(`phone: ${error.message}`));
  await phone.goto(url);
  await phone.getByLabel('Workspace key', { exact: true }).fill(token);
  await phone.getByRole('button', { name: 'Sign in', exact: true }).click();
  const message = phone.getByLabel('Message', { exact: true });
  const drawer = () =>
    phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
  const onPhone = async (...expected) => {
    const images = phone.getByLabel('Attached images').getByRole('img');
    await until(`${JSON.stringify(expected)} on the phone`, async () => {
      const shown = await images.evaluateAll((all) => all.map((i) => [i.alt, i.naturalWidth]));
      return JSON.stringify(shown) === JSON.stringify(expected);
    });
  };
  const openOnPhone = async (title, scratch = false) => {
    await drawer();
    await phone.getByRole('tab', { name: scratch ? /^Active/ : /^History/ }).click();
    await phone
      .locator(scratch ? '.scratch-item' : '.conversation-item', { hasText: title })
      .click();
  };
  await openOnPhone('Image conversation', true);
  await onPhone(['alone.png', 640]);
  await openOnPhone(newChatDraft, true);
  await onPhone(['pasted.png', 900]);
  await openOnPhone(chatTitle);
  await until('the reply on the phone', async () => (await message.inputValue()) === chatDraft);
  await onPhone(['chosen.png', 1600]);
  const relayDrafts = () => JSON.parse(readFileSync(at('relay/drafts.json'), 'utf8')).drafts;
  const relayImages = () => new Set(readdirSync(at('relay/images')));
  for (const { hash } of images) assert(relayImages().has(hash), 'the relay holds each image');
  log('the phone shows every draft with its image');

  // A photo attached on the phone reaches the desktop's composer, its bytes the image store.
  report.phoneImage = await phone.evaluate(attachNoise, {
    name: 'phone.png',
    width: 1200,
    height: 800,
  });
  const attachedAt = Date.now();
  const photo = await attached(page, 'phone.png');
  report.phoneToDesktopMs = Date.now() - attachedAt;
  assert.deepEqual([photo.naturalWidth, photo.count], [1200, 2]);
  const photoHash = photo.src.split('/').at(-1);
  const kept = readFileSync(keptFile(photoHash));
  assert.equal(createHash('sha256').update(kept).digest('hex'), photoHash);
  assert.equal(kept.length, report.phoneImage);
  await picture(page, 'native-from-phone.png');
  await phone.screenshot({ path: join(output, 'phone.png') });
  log(`a photo of the phone's shows on the desktop, ${report.phoneToDesktopMs} ms after`);
  // Removed on the phone, the desktop's own goes there too.
  await phone.getByRole('button', { name: 'Remove chosen.png' }).click();
  const only = (page, name) =>
    page.waitFor((name) => {
      const images = [...document.querySelectorAll('[aria-label="Attached images"] img')];
      return images.map((img) => img.alt).join() === name;
    }, name);
  await only(page, 'phone.png');
  log('an image removed on the phone leaves the desktop');

  // What the phone writes while the app is closed shows once it opens again, with the photo.
  await close(page);
  const elsewhere = `${chatDraft}, gone on with on the phone`;
  await message.fill(elsewhere);
  await until('the edit on the relay', () =>
    relayDrafts().some(({ entry }) => entry.text === elsewhere && entry.images.length === 1),
  );
  page = await open();
  await openRow(page, chatTitle);
  await value(page, elsewhere);
  assert.equal((await attached(page, 'phone.png')).count, 1);
  log('the desktop opens again with what the phone wrote and attached');
  // And one of the desktop's shows on the phone.
  await attach(page, 'desktop.png', true, 700, 500);
  await onPhone(['phone.png', 1200], ['desktop.png', 700]);
  log('an image attached on the desktop shows on the phone');

  // Emptied and discarded on the phone, nothing of them is left on either for the next start.
  for (const name of ['phone.png', 'desktop.png'])
    await phone.getByRole('button', { name: `Remove ${name}` }).click();
  await message.fill('');
  for (const title of ['Image conversation', newChatDraft]) {
    await drawer();
    await phone.getByRole('tab', { name: /^Active/ }).click();
    await phone.getByRole('button', { name: `Discard draft: ${title}` }).click();
    await phone.keyboard.press('Escape');
  }
  await value(page, '');
  await only(page, '');
  await page.waitFor(() => !document.querySelector('.scratch-item'));
  await until('the relay to hold none', () =>
    relayDrafts().every(({ entry }) => entry.cleared && !entry.images?.length),
  );
  assert(!JSON.stringify(savedWorkspace(data)).includes(nonce));
  await close(page);
  assert.deepEqual(savedDrafts(), []);
  assert.deepEqual(errors, []);
  Object.assign(report, {
    savedOnClose: drafts.map(({ key, text, images }) => ({
      key: key.split(':')[0],
      text,
      images: images.map(({ name, bytes }) => ({ name, bytes })),
    })),
    restoredAfterRelaunch: true,
    sameOnThePhone: true,
    workspaceExcludesDrafts: true,
    clearedDraftsRemoved: true,
    runtimeErrors: errors,
    passed: true,
  });
  log(
    'DRAFTS_NATIVE_PASSED: drafts and their images saved on a title-bar close, back after a relaunch, spared by the image sweep, the same on a phone through a relay, kept out of the workspace, and gone once cleared.',
  );
} catch (error) {
  failure = error;
  await picture(page, 'native-failure.png').catch(() => {});
} finally {
  if (failure) await page?.button('Close window').catch(() => {});
  await browser?.close().catch(() => {});
  await sleep(1500);
  desktop.close();
  relay.closeAllConnections();
  relay.close();
  // The pairing the app saved for its QA identity, in Windows' credentials.
  try {
    const listed = execFileSync('cmdkey', ['/list'], { encoding: 'utf8', windowsHide: true });
    for (const [, target] of listed.matchAll(
      new RegExp(`target=(${identifier.replace(/\./g, '\\.')}/relay/[0-9a-f-]+)`, 'g'),
    ))
      execFileSync('cmdkey', [`/delete:${target}`], { windowsHide: true });
  } catch {
    // Left in Windows' credentials, under the QA identifier alone.
  }
  writeFileSync(
    join(output, 'native-result.json'),
    JSON.stringify({ ...report, failure: failure && String(failure) }, null, 2),
  );
  await sleep(500);
  if (!process.env.DRAFTS_QA_KEEP)
    await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }).catch(
      () => {},
    );
}
if (failure) throw failure;
process.exit(0);
