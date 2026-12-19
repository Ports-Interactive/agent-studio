// Identical offline relay snapshots for type scale, wrapping and spacing.
// The two pages use separate loopback servers and fresh browser profiles.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { randomUUID } from 'node:crypto';
import { chromium, webkit } from 'playwright';
import { createRelay } from '../../relay/server.ts';
import { largeWorkspace, installation } from '../../tests/large-workspace.ts';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';
import { identityCheck, verifyIdentity } from './identity.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const webDirectory = resolve(root, 'build');
assert(existsSync(join(webDirectory, 'service-worker.js')), 'Build the Svelte reference first.');
const lab = resolve(root, 'artifacts/gpui');
mkdirSync(lab, { recursive: true });
const out = mkdtempSync(join(lab, 'type-'));
console.log(out);
const { fleet, conversations } = largeWorkspace();
const sample = conversations.find((c) => c.title === 'Long performance chat');
assert.equal(sample.messages.length, 34);
assert.equal(sample.settings.provider, 'claude');
assert.equal(sample.settings.model, 'opus');

async function original() {
  const key = randomUUID();
  const directory = mkdtempSync(join(out, 'isolated-'));
  const server = createRelay({ token: key, directory, webDirectory });
  await new Promise((ok, fail) => server.once('error', fail).listen(0, '127.0.0.1', ok));
  return {
    key,
    origin: 'http://127.0.0.1:' + server.address().port,
    async close() {
      server.closeAllConnections();
      await new Promise((done) => server.close(done));
    },
  };
}

async function reference(page, relay, identity) {
  await page.goto(relay.origin);
  await page.getByLabel('Workspace key', { exact: true }).fill(relay.key);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await page.getByLabel('Message', { exact: true }).waitFor();
  await identity.welcome(page);
  const open = page.getByRole('button', { name: 'Open conversations', exact: true });
  if (await open.isVisible()) await open.click();
  await identity.drawer(page);
  await page.locator('.conversation-item', { hasText: sample.title }).click();
  await page.waitForFunction(
    () => document.querySelectorAll('[data-testid=message]').length === 34,
  );
  await page.evaluate(() => document.fonts.ready);
  await pause(650);
  return page.evaluate(() => {
    const wanted = {
      name: 'Long performance chat',
      user: 'Please update module 16.',
      model: 'Opus',
      work: 'Work history',
      heading: 'Reply 17',
      text: 'The change keeps the saved history intact',
      code: 'export',
      undo: 'Undo edits',
      rewind: 'Rewind here',
      footer: 'Files edited',
    };
    const rect = (node) => {
      const { left, top, width, height } = node.getBoundingClientRect();
      return [left, top, width, height].map((n) => Math.round(100 * n) / 100);
    };
    const result = {};
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walk.nextNode(); node; node = walk.nextNode()) {
      const line = node.textContent.trim();
      const key = Object.keys(wanted).find((k) => line.startsWith(wanted[k]));
      if (!key) continue;
      const el = node.parentElement;
      if (key === 'model' && !el.closest('.message-heading')) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const [x, y, w, h] = rect(range);
      if (!w || !h || x + w <= 0 || x >= innerWidth || y + h <= 0 || y >= innerHeight) continue;
      const s = getComputedStyle(el);
      const areas = [];
      for (let p = el; p && areas.length < 5; p = p.parentElement) {
        const a = getComputedStyle(p);
        areas.push({
          tag: p.localName + '.' + p.className,
          box: rect(p),
          gap: a.gap,
          margin: a.margin,
          padding: a.padding,
          max: a.maxWidth,
          border: parseFloat(a.borderLeftWidth),
        });
      }
      result[key] = {
        rect: [x, y, w, h],
        lines: Array.from(range.getClientRects()).map((b) => [b.left, b.top, b.width, b.height]),
        font: s.fontFamily,
        weight: s.fontWeight,
        size: s.fontSize,
        height: s.lineHeight,
        tracking: s.letterSpacing,
        areas,
      };
    }
    return result;
  });
}

async function candidate(page, relay, identity) {
  const until = async (check, what) => {
    const end = Date.now() + 45000;
    for (;;) {
      const frame = await page.evaluate(() => window.studioFrame);
      if (frame && check(frame)) return frame;
      assert(Date.now() < end, 'Reach ' + what);
      await pause(75);
    }
  };
  const tap = async (key) => {
    const frame = await until((s) => s.controls?.[key], 'tap ' + key);
    const [x, y, w, h] = frame.controls[key];
    assert(w > 0 && h > 0);
    await page.touchscreen.tap(x + w / 2, y + h / 2);
  };
  await page.goto(relay.origin + '/?qa=1');
  const entry = await until(
    (s) => !s.ready && s.relay === 'Disconnected' && s.controls?.pair,
    'GPUI sign-in',
  );
  const [x, y, w] = entry.controls.pair;
  await page.touchscreen.tap(x + w / 2, y - 29);
  await page.keyboard.insertText(relay.key);
  await pause(150);
  await tap('pair');
  const loaded = await until(
    (s) =>
      s.ready &&
      s.chats === conversations.length &&
      (s.controls['nav-search'] || s.controls['open-nav']),
    'Synthetic workspace',
  );
  await identity.welcome(page);
  if (!loaded.controls['nav-search']) {
    await tap('open-nav');
    await until((s) => s.drawer && s.navigation.drawer.phase === 'rest', 'Open sidebar');
  }
  await identity.drawer(page);
  await tap('nav-search');
  await page.keyboard.insertText(sample.title);
  await until(
    (s) => s.controls['clear-search'] && !s.navigation.searching && s.controls['open-' + sample.id],
    'Long performance chat',
  );
  await pause(500);
  await tap('open-' + sample.id);
  const frame = await until(
    (s) =>
      !s.drawer &&
      !s.loadingChat &&
      s.messages === 34 &&
      s.provider === 'claude' &&
      s.reader?.following &&
      s.controls['reading-row-33'],
    'Opus reply',
  );
  assert(!frame.error && !frame.warning);
  if (frame.controls['clear-search']) await tap('clear-search');
  await pause(700);
  return page.evaluate(() => {
    const { controls, reader, feed, scale } = window.studioFrame;
    const visible = Object.fromEntries(
      Object.entries(controls).filter(([key]) =>
        /^reading-(row|bubble|header)-3[0-3]$|^work-|^undo-edits-|^chat-time$|^composer/.test(key),
      ),
    );
    return { scale, feed, reader, visible };
  });
}

async function capture(browser, width, height, gpui) {
  const relay = gpui ? await pwaFixture() : await original();
  const profile = await browser.newContext({
    ...phone,
    viewport: { width, height },
    colorScheme: 'dark',
    reducedMotion: 'no-preference',
  });
  const page = await profile.newPage();
  const tag = [browser.browserType().name(), width, gpui ? 'gpui' : 'svelte'].join('-');
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.replaceAll(relay.key, '[fixture]')));
  try {
    await testDevice(relay, installation.id).call(
      'v1/state',
      { revision: 0, workspace: { fleet, conversations } },
      'PUT',
    );
    const identity = identityCheck(out, tag, width, gpui);
    const metrics = await (gpui ? candidate : reference)(page, relay, identity);
    metrics.identity = identity.result;
    await page.screenshot({ path: join(out, tag + '.png'), scale: 'css' });
    writeFileSync(join(out, tag + '.json'), JSON.stringify(metrics, null, 2));
    assert.deepEqual(errors, []);
    console.log(tag, 'sampled');
    return metrics;
  } catch (error) {
    const status = await page.evaluate(() => {
      const s = window.studioFrame;
      return (
        s && {
          chats: s.chats,
          messages: s.messages,
          drawer: s.drawer,
          reader: s.reader?.following,
          provider: s.provider,
          g: s.navigation,
          nav: Object.keys(s.controls || {}).filter((k) => k.startsWith('open-')).length,
        }
      );
    });
    console.log(tag, status);
    throw error;
  } finally {
    await profile.close();
    await relay.close();
  }
}

function verify(reference, candidate, width) {
  const { reader, visible } = candidate;
  const check = (a, b, tolerance, label) =>
    assert(
      Number.isFinite(a) && Number.isFinite(b) && Math.abs(a - b) <= tolerance,
      label + ' at ' + width + 'px: expected ' + b + ' ±' + tolerance + ', got ' + a,
    );
  const runs = reader.runs.filter(([id]) => id === 33).map((row) => row.slice(1));
  assert.equal(runs.length, 4, 'Heading, text, code and closing text');
  const [heading, intro, code, closing] = runs;
  const row = visible['reading-header-33'];
  const history = Object.entries(visible).find(([id]) => id.startsWith('work-History-'))?.[1];
  const undo = Object.entries(visible).find(([id]) => id.startsWith('undo-edits-'))?.[1];
  const files = Object.entries(visible).find(([id]) => id.startsWith('work-Files-'))?.[1];
  assert(history && row && files && undo, 'Rendered heading, history, files and undo controls');
  assert(files[1] + files[3] <= undo[1], 'Time and files precede the revision actions');
  assert(history[3] >= 36, 'Retain the larger touch target');
  const wanted = reference.text.areas[0].box;
  check(closing[0], wanted[0], 1, 'Body inset');
  check(closing[2], wanted[2], 1, 'Body width');
  check(closing[3], wanted[3], 1, 'Body line count');
  check(heading[3], 22.5, 0.5, 'Heading line height');
  check(intro[1] - heading[1] - heading[3], 10, 0.5, 'Gap after heading');
  check(code[0] - heading[0], 17, 0.5, 'Inset within code block');
  check(code[1] - intro[1] - intro[3], 55, 1, 'Space above code including touch controls');
  check(closing[1] - code[1] - code[3], 29, 1, 'Space below code including padding');
  check(heading[1] - row[1] - row[3], 42, 1, 'Collapsed history between label and answer');
  if (width === 844) {
    const [_, top, , span] = reader.bounds;
    const shown = Math.min(top + span, closing[1] + closing[3]) - Math.max(top, closing[1]);
    assert(shown >= 22, 'One or more lines of prose visible in short landscape');
  } else {
    const prompt = visible['reading-bubble-32'];
    // Probe::bounds is an inset-0 absolute child, so compare it with the
    // reference padding box (inside the single-pixel border) on each axis.
    const { box: original, border } = reference.user.areas[0];
    assert.equal(border, 1);
    assert(prompt, 'Prompt measurable above the final reply');
    check(prompt[0], original[0] + border, 1, 'User bubble inset');
    check(prompt[2], original[2] - 2 * border, 1, 'User bubble width');
    check(prompt[3], original[3] - 2 * border, 1, 'User bubble line count');
    check(
      closing[1] - heading[1],
      wanted[1] - reference.heading.areas[0].box[1],
      2,
      'Reply rhythm through code',
    );
    check(row[0], reference.model.areas[0].box[0], 1, 'Model title inset');
    check(history[0], reference.work.areas[1].box[0], 1, 'Work history control');
    assert.equal(reference.name.weight, '500');
    assert.equal(reference.work.weight, '500');
    assert.equal(reference.heading.weight, '600');
    assert.equal(reference.model.weight, '600');
  }
}

for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  const browser = await launch(engine);
  try {
    for (const [width, height] of [
      [390, 844],
      [1180, 820],
      [844, 390],
    ]) {
      const original = await capture(browser, width, height, false);
      const gpui = await capture(browser, width, height, true);
      verify(original, gpui, width);
      verifyIdentity(original.identity, gpui.identity, width);
      console.log(engine.name(), width, 'matched baseline geometry');
    }
  } finally {
    await browser.close();
  }
}
