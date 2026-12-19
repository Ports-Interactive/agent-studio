// The two ordinary production PWAs get independent loopback sessions on
// identical relays. No application QA hooks, mocks or saved browser data.
import assert from 'node:assert/strict';
import { join, basename } from 'node:path';
import fs from 'node:fs';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { publicFiles, servePublic } from '../../../relay/web.ts';
import { fixture, pwaFixture, testDevice } from '../../relay-client/tests/fixture.mjs';
import { phone, phoneOptions } from '../phone.mjs';
import { stream } from './web-delivery.mjs';
import { idleDetail } from './idle.mjs';
import { watchPaint } from './watch-paint.mjs';
import { changedFeed } from './paint.mjs';
import { measure, meter } from './sample.mjs';
import { choose, navigation, onDocument, swipe, type } from './presentation.mjs';
import { workload } from './workload.mjs';
import { fresh, root } from './isolation.mjs';

const switches = process.argv.slice(2);
const out = fresh('web-pair-');
const sample = workload({ long: switches.includes('--long') });
const built = publicFiles(join(root, 'build'));
assert(built.has('/service-worker.js'), 'Run npm run build first');
// The tiny paging fixture deliberately returns one chat at a time.
// Use the real relay/server.ts chatsAnswerBudget for matched production UI.
const answer = 32_000_000;
const svelteFixture = (options) =>
  fixture({ ...options, serve: (req, res) => servePublic(req, res, built) });

// Browser Resource Timing does not include all service worker fetches.
// Count the complete public responses at the origin too, including install.
// The observer never receives API data, request headers or session cookies.
function network() {
  const total = { responses: 0, bytes: 0, mainWasm: 0, withoutLength: 0 };
  return {
    total,
    publicObserver(file, size) {
      assert(!file.startsWith('/v1/'));
      total.responses++;
      if (measure && Number.isSafeInteger(size) && size >= 0) total.bytes += size;
      else if (!Number.isSafeInteger(size) || size < 0) total.withoutLength++;
      if (/^\/studio_bg(?:[.-][a-f0-9]+)?\.wasm$/.test(file)) total.mainWasm++;
    },
  };
}
console.log('Screens', out);
console.log('Corpus', basename(sample.folder), sample.size, sample.target.messages.length);

const inspectEdits = switches.includes('--edits');
if (inspectEdits)
  assert(!measure && !switches.includes('--stream') && !switches.includes('--long'),
    'Use the 34-message history for the separate visual inspection');
const controller = await meter();
const records = [];
async function journey(engine, gpui) {
  const id = engine.name() + '-' + (gpui ? 'gpui' : 'svelte');
  const wire = network();
  const options = { answer, publicObserver: wire.publicObserver };
  const relay = await (gpui ? pwaFixture(options) : svelteFixture(options));
  const server = await engine.launchServer({ ...phoneOptions(engine), host: '127.0.0.1' });
  const browser = await engine.connect(server.wsEndpoint());
  const record = { id, bytes: sample.size, messages: sample.target.messages.length };
  const { fleet, conversations, pins } = sample.workspace;
  const device = testDevice(relay, sample.installation.id);
  const context = await browser.newContext(phone);
  const page = await context.newPage();
  page.setDefaultTimeout(180000);
  const testRest = !measure && gpui && switches.includes('--rest');
  const detail = measure && engine === chromium && switches.includes('--idle-detail');
  if (testRest || detail) await page.addInitScript(watchPaint);
  await page.addInitScript(onDocument, measure);
  const cdp = engine === chromium ? await context.newCDPSession(page) : null;
  const errors = [];
  // A WebKit reload during a same-origin sync poll can surface a cancelled
  // revision as a page error. Restart between requests on both clients.
  const pending = new Set();
  page.on('request', (r) => {
    if (r.url().startsWith(relay.origin + '/v1/')) pending.add(r);
  });
  for (const event of ['requestfinished', 'requestfailed'])
    page.on(event, (r) => pending.delete(r));
  const shot = async (name) => {
    await page.evaluate(() => document.fonts.ready);
    await pause(600);
    return page.screenshot({ path: join(out, id + '-' + name + '.png'), scale: 'css' });
  };
  const role = (name) => page.getByRole('button', { name, exact: typeof name === 'string' });
  const tap = async (element) => {
    await element.first().waitFor();
    const b = await element.first().boundingBox();
    assert(b && b.width > 0 && b.height > 0, 'Expected reachable control');
    await page.touchscreen.tap(b.x + b.width / 2, b.y + b.height / 2);
  };
  const input = (name) =>
    gpui
      ? page.getByRole('textbox', { name, exact: true })
      : page.getByLabel(name, { exact: true });
  const edit = async (name, text) => {
    if (name === 'Message' && gpui && (await role('Write a message').count()))
      await tap(role('Write a message'));
    await input(name).focus();
    if (!gpui) {
      assert(await input(name).evaluate((el) => el === document.activeElement));
      if (text) await page.keyboard.insertText(text);
      return;
    }
    await page.waitForFunction(
      (n) =>
        document.activeElement?.getAttribute('aria-label') === n &&
        ['INPUT', 'TEXTAREA'].includes(document.activeElement.tagName),
      name,
    );
    if (text) await page.keyboard.insertText(text);
  };
  const open = async (chat, label) => {
    await tap(role('Open conversations'));
    const row = gpui
      ? role(new RegExp('^' + chat.title + '(,|$)'))
      : page.locator('.conversation-item', { hasText: chat.title });
    await row.first().waitFor();
    if (label === 'open') {
      const tab = page.getByRole('tab', { name: /^Active/ }).first();
      await tab.waitFor();
      await page.waitForFunction(
        (n) =>
          Array.from(document.querySelectorAll('[role=tab][aria-selected=true]')).some(
            (el) =>
              el.getAttribute('aria-description') === n + ' conversations' ||
              el.textContent.trim().replace(/\s+/g, '') === 'Active' + n,
          ),
        conversations.length,
        { timeout: 15000 },
      );
      await shot('sidebar');
    }
    record[label + 'Ms'] = await choose(page, gpui, chat, () => tap(row));
    if (gpui) await role('Write a message').or(input('Message')).first().waitFor();
    else await input('Message').waitFor();
  };
  const draft = async (expected) => {
    await edit('Message');
    await page.waitForFunction((text) => document.activeElement.value === text, expected);
  };
  page.on('pageerror', (e) => errors.push(e.message.replaceAll(relay.key, '[isolated]')));
  let signedIn = false;
  try {
    await device.call(
      'v1/state',
      { revision: 0, workspace: { fleet, conversations, pins } },
      'PUT',
    );
    await page.goto(relay.origin);
    await input('Workspace key').waitFor();
    assert(!(await page.evaluate(() => window.studioFrame)), 'No QA probe');
    record.login = await navigation(page, 'login');
    await shot('login');
    await edit('Workspace key', relay.key);
    await role('Sign in').first().waitFor();
    await page.waitForFunction(
      () => !document.querySelector('[aria-label="Sign in"][aria-disabled="true"]'),
    );
    await tap(role('Sign in'));
    await role('Open conversations').waitFor();
    signedIn = true;
    await input('Message').waitFor();
    await shot('welcome');
    await page.waitForFunction(() => navigator.serviceWorker.controller?.state === 'activated');
    assert(wire.total.responses > 0 && (gpui ? wire.total.mainWasm > 0 : !wire.total.mainWasm));
    assert.equal(wire.total.mainWasm, gpui ? 1 : 0, id + ' static program delivery');
    assert.equal(wire.total.withoutLength, 0, 'All static responses must have a known size');
    if (measure) record.installed = { ...wire.total };
    for (let attempt = 0; attempt < 80; attempt++) {
      if (pending.size === 0) {
        await pause(80);
        if (!pending.size) break;
      } else await pause(50);
    }
    assert.equal(pending.size, 0, 'Finish active sync before reloading');
    await page.reload();
    await input('Message').waitFor();
    console.log(id, 'authenticated and restored');
    record.warm = await navigation(page, 'warm');
    await open(sample.target, 'open');
    await shot('chat');
    if (inspectEdits) {
      // The same final assistant message on both clients has 13 changes.
      // Drive only the released controls, including the scrollable region.
      const atEnd = role(/^Files edited\s*13$/).last();
      await atEnd.waitFor({ timeout: 12000 });
      await tap(atEnd);
      const jump = gpui
        ? role('Jump to latest').first()
        : page.locator('button[aria-label="Jump to latest"]');
      await jump.waitFor({ timeout: 12000 });
      if (gpui) await tap(jump);
      else await jump.tap({ timeout: 12000 });
      await jump.waitFor({ state: 'hidden', timeout: 12000 });
      const file = gpui
        ? role(/module-0\.ts/).first()
        : page.locator('summary[title$="module-0.ts"]').first();
      await file.waitFor({ timeout: 12000 });
      await shot('edits');
      await tap(file);
      const region = page.getByRole('region', { name: /Diff for .*module-0\.ts/ });
      await region.waitFor({ timeout: 12000 });
      const checkEdge = async (end) => {
        if (!gpui) return;
        const box = await region.boundingBox();
        const feed = await page.getByRole('log').boundingBox();
        assert(box && feed, 'The chat and the diff have visible bounds');
        // The browser's accessibility projection clips rectangles to
        // the chat. A cropped hunk can have its bottom on the expected
        // boundary even with the last rows still behind the composer.
        assert(box.height >= 418, 'Expose the entire 420 px patch at the phone viewport');
        if (end) assert(box.y + box.height <= feed.y + feed.height + 1, 'End above composer');
        else assert(box.y >= feed.y - 1, 'Home below toolbar');
      };
      const first = await shot('edit-start');
      await tap(region);
      await page.keyboard.press('End');
      const last = await shot('edit-end');
      await checkEdge(true);
      assert(changedFeed(first, last) > 1500, 'End must render a different part of the patch');
      await page.keyboard.press('Home');
      const back = await shot('edit-return');
      await checkEdge(false);
      assert(changedFeed(last, back) > 1500, 'Home must repaint the initial rows');
      assert.deepEqual(errors, []);
      console.log(id, 'opened the last reply and navigated the first recorded hunk');
      return;
    }
    if (testRest) {
      await pause(1800);
      const rest = await page.evaluate(() => window.waitForRest());
      assert(rest.backend.length, 'Observe the application graphics calls');
      // A single poll can wake the compositor, a continuous redraw cannot
      // yield several consecutive frames without callbacks or drawing.
      assert(rest.flags.includes('0000'), 'Uninterrupted drawing in a quiet chat ' + rest.flags);
      console.log(id, 'drawing settled', rest.backend.join(', '));
    }
    if (measure) {
      await pause(1800);
      const pid = server.process().pid;
      if (cdp && detail) {
        record.detail = await idleDetail({ browser, cdp, controller, page, pid });
        record.idle = record.detail[0].tree;
        record.settled = record.detail[1].tree;
      } else {
        record.idle = await controller.observe(pid);
        if (cdp) record.v8 = await cdp.send('Runtime.getHeapUsage');
        await pause(3500);
        record.settled = await controller.observe(pid);
      }
      assert(record.idle.live > 1 && record.settled.live > 1, 'Include the renderer processes');
    }
    await edit('Message');
    record.keys = await type(page, 'sample');
    await draft('sample');
    // There is no heartbeat in this paired workspace. Both clients
    // must retain the text without offering a send to the offline host.
    const send = role('Send message').first();
    await send.waitFor();
    assert(await send.isDisabled(), id + ' offered delivery to an offline computer');
    await shot('typing');
    await open(sample.second, 'second');
    await draft('');
    await open(sample.target, 'return');
    await draft('sample');
    if (cdp) record.swipe = await swipe(page, cdp, shot);
    if (switches.includes('--stream')) {
      record.delivery = await stream({
        page,
        gpui,
        device,
        sample,
        tap,
        role,
        shot,
        edit,
        open,
        controller,
        pid: server.process().pid,
        id,
      });
    }
    assert.deepEqual(errors, []);
    console.log(id, 'switched and restored');
    if (measure) record.total = { ...wire.total };
    records.push(record);
    if (measure) fs.writeFileSync(join(out, 'browsers.json'), JSON.stringify({ records }, null, 2));
  } catch (error) {
    if (signedIn) await shot('failure').catch(() => {});
    if (errors.length) console.error(errors);
    throw Error(id + ' ' + error.stack.replaceAll(relay.key, '[isolated]'));
  } finally {
    await browser.close();
    await server.close();
    await relay.close();
  }
}

try {
  for (const engine of [chromium, webkit]) {
    if (
      (switches.includes('--chromium') && engine !== chromium) ||
      (switches.includes('--webkit') && engine !== webkit)
    )
      continue;
    for (const gpui of switches.includes('--reverse') ? [true, false] : [false, true]) {
      if ((switches.includes('--gpui') && !gpui) || (switches.includes('--svelte') && gpui))
        continue;
      await journey(engine, gpui);
    }
  }
} finally {
  await controller?.close();
}
console.log('Passed', out);
