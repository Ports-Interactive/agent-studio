// Exercise the production UI and notification bridge at a reserved HTTPS
// origin. Route every request to memory or the 1.x loopback relay. Never
// enable a real service worker, permission prompt, delivery or OS badge.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFileSync, mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { launch, phone } from './phone.mjs';
import { browserEntry } from '../web/entry.mjs';
import { buildAlerts } from '../alerts/build.mjs';
import { localRelay, origin, path, code } from '../alerts/tests/local-push.mjs';
import { synthetic } from '../alerts/tests/push.mjs';

const out = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(out, { recursive: true });
const dir = mkdtempSync(join(out, 'notifications-'));
console.log(dir);
const staticFile = (name) => readFileSync(new URL('../target/web/' + name, import.meta.url));
const release = await buildAlerts(true);
const moduleBytes = staticFile('studio_bg.wasm');
const { id, script } = browserEntry(moduleBytes);
const files = new Map([
  ['prepare.html', ['text/html', '<!doctype html><title>Setup</title>']],
  ['index.html', ['text/html', staticFile('index.html')]],
  ['studio_bg.wasm?v=' + id, ['application/wasm', moduleBytes]],
  ['studio.js', ['text/javascript', staticFile('studio.js')]],
  ['usage-worker.js', ['text/javascript', staticFile('usage-worker.js')]],
  ['usage_bg.wasm', ['application/wasm', staticFile('usage_bg.wasm')]],
  ['usage.js', ['text/javascript', staticFile('usage.js')]],
  ['appearance.js', ['text/javascript', staticFile('appearance.js')]],
  [
    'app.js',
    [
      'text/javascript',
      'if (!window.fixture?.worker || navigator.serviceWorker !== window.fixture.worker || Notification !== window.fixture.permission) throw Error("Expected an isolated notification test");\n' +
        release.page +
        script,
    ],
  ],
  ['icon-192.png', ['image/png', staticFile('icon-192.png')]],
  ['icon-512.png', ['image/png', staticFile('icon-512.png')]],
  ['apple-touch-icon.png', ['image/png', staticFile('apple-touch-icon.png')]],
  ['manifest.webmanifest', ['application/manifest+json', staticFile('manifest.webmanifest')]],
]);
const routes = [
  '/v1/browser-session',
  '/v1/heartbeat',
  '/v1/state/revision',
  '/v1/state/meta',
  '/v1/state/manifest',
  '/v1/state/chats',
  '/v1/state/patch',
  '/v1/drafts/read',
  '/v1/drafts/write',
  '/v1/notification-view',
  '/v1/push',
  '/v1/push/test',
  '/v1/workflows/list',
  '/v1/workflows/read',
  '/v1/workspace-admin',
  '/v1/workspace-admin/workspaces',
];

// Production builds don't publish QA geometry. Locate the first gap
// below the Appearance card in the rendered phone settings. The next
// card is Notifications. Its heading and one-line status fix the action
// row position independently of theme swatch and available font counts.
async function notificationRow(page, name) {
  await page.mouse.move(173, 461);
  const scroll = async (deltaY) => {
    if (name === 'chromium') await page.mouse.wheel(0, deltaY);
    else
      await page.evaluate((deltaY) => {
        const clientX = 173,
          clientY = 461;
        document
          .elementFromPoint(clientX, clientY)
          .dispatchEvent(
            new WheelEvent('wheel', { clientX, clientY, deltaY, bubbles: true, cancelable: true }),
          );
      }, deltaY);
    await pause(265);
  };
  for (const end = Date.now() + 18000; Date.now() < end;) {
    const pixels = await page.screenshot({ scale: 'css' });
    const top = await page.evaluate(async (bytes) => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + bytes;
      await image.decode();
      const canvas = document.createElement('canvas');
      canvas.width = image.width;
      canvas.height = image.height;
      const ctx = canvas.getContext('2d');
      ctx.drawImage(image, 0, 0);
      const edge = ctx.getImageData(4, 0, 1, image.height).data;
      const inside = ctx.getImageData(21, 0, 1, image.height).data;
      let gap = 0;
      for (let y = 62; y < image.height - 2; y++) {
        const i = y * 4;
        if ([0, 1, 2].every((k) => Math.abs(edge[i + k] - inside[i + k]) < 2)) {
          gap++;
        } else {
          if (gap >= 15 && gap <= 22 && y > 100) return y;
          gap = 0;
        }
      }
      return null;
    }, pixels.toString('base64'));
    if (top && top < phone.viewport.height - 245) return top + 99;
    await scroll(top ? 250 : 350);
  }
  throw Error('Find the Notifications card in the phone settings');
}

async function app(engine) {
  const relay = await localRelay();
  const browser = await launch(engine);
  const errors = [],
    requests = [];
  const name = engine.name();
  // Playwright's built-in blocker reads navigator.serviceWorker in every
  // sandboxed iframe and triggers SecurityError even in a blank document.
  // Reject real registrations at the prototype, replace the top-level
  // Navigator with the inert test object and fail closed before app startup.
  const context = await browser.newContext(phone);
  await context.addInitScript(() => {
    if (typeof ServiceWorkerContainer !== 'undefined')
      Object.defineProperty(ServiceWorkerContainer.prototype, 'register', {
        value() {
          throw Error('Unexpected service worker registration');
        },
      });
  });
  const page = await context.newPage();
  try {
    const chat = randomUUID(),
      other = randomUUID(),
      device = randomUUID();
    const first = relay.chat(chat, 'Reading');
    const second = relay.chat(other, 'Open this notification');
    await relay.put([first, second]);
    await relay.serve(context, files, routes, (key, status, view) =>
      requests.push({ key, status, view }),
    );
    page.setDefaultTimeout(30000);
    page.on('pageerror', (error) => errors.push(error.name));
    await page.addInitScript(synthetic, { chat, other, subscription: relay.device(name) });
    const shot = async (stage) => {
      await pause(400);
      await page.screenshot({ path: join(dir, name + '-' + stage + '.png'), scale: 'css' });
    };
    const until = async (check, label) => {
      for (const end = Date.now() + 25000; Date.now() < end;) {
        if (await check()) return;
        if (errors.length) throw Error(errors.join(','));
        await pause(75);
      }
      throw Error(label);
    };
    const count = (key) =>
      requests.filter((r) => r.key === key && r.status >= 200 && r.status < 300).length;
    const shown = (id) => requests.some((r) => r.view?.conversationId === id && r.status === 200);
    await page.goto(origin + path + 'prepare.html');
    await page.evaluate(
      async ({ device, code }) => {
        localStorage.setItem('studio-gpui.device', device);
        const response = await fetch('/v1/browser-session', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ environmentId: device, token: code }),
        });
        if (!response.ok) throw Error('Failed to pair synthetic browser');
      },
      { device, code },
    );
    await page.goto(origin + path + '#conversation=' + chat);
    await page.waitForFunction(() => document.documentElement.dataset.ready === 'true');
    await until(() => shown(chat), 'Open the original notification');
    assert.equal(new URL(page.url()).hash, '');
    await page.waitForFunction(() => window.log.includes('badge:2'));
    assert(
      await page.evaluate(
        () =>
          !window.studioFrame && !window.studioHost.inspecting() && window.studioAlerts.supported(),
      ),
    );
    await shot('chat');
    // Leave a real unsent edit in the first chat. Focusing Settings,
    // changing permission and opening a notice must never move the edit
    // to the conversation selected by the new notice.
    await page.touchscreen.tap(107, phone.viewport.height - 60);
    const draft = 'Keep this unsent reply in the original conversation';
    await page.keyboard.insertText(draft);
    const saved = async () => {
      const { drafts } = await relay.host.call('v1/drafts/read', { since: 0 });
      assert(!drafts.some((d) => d.key === 'chat:' + other && d.text));
      return drafts.some((d) => d.key === 'chat:' + chat && d.text === draft);
    };
    await until(saved, 'Retain the draft in the original chat');
    await shot('draft');
    const whileOpen = requests.length;
    await page.keyboard.press('Control+,');
    await until(() => count('GET /v1/push') > 0, 'Open Notifications in Settings');
    await until(
      () =>
        requests.slice(whileOpen).some((r) => r.view?.conversationId === null && r.status === 200),
      'Release the chat reading lease on the Settings page',
    );
    await shot('settings');
    const y = await notificationRow(page, name);
    await shot('notifications');
    const enable = page.getByRole('button', { name: 'Enable notifications', exact: true });
    await enable.waitFor();
    const toggle = () => page.touchscreen.tap(86, y);
    const permission = (state) =>
      page.evaluate((state) => {
        fixture.permission.next = state;
      }, state);
    const attempts = () => page.evaluate(() => log.filter((s) => s === 'request').length);
    // Some engines reject synchronously when a system prompt cannot
    // open. A subsequent explicit press must still be able to request it.
    await permission('reject');
    await toggle();
    await page.waitForFunction(() => log.includes('request'));
    await shot('permission-failed');
    assert.deepEqual(errors, []);
    assert.equal(count('PUT /v1/push'), 0);
    assert.equal(await attempts(), 1);
    await permission('denied');
    await toggle();
    await page.waitForFunction(() => fixture.permission.permission === 'denied');
    await shot('blocked');
    assert(await enable.isDisabled(), 'Blocked state disables the permission action');
    await toggle();
    await pause(300);
    assert.equal(await attempts(), 2, 'Blocked permissions must not prompt again');
    assert.equal(count('PUT /v1/push'), 0);

    // Permission changes in the operating system are observed again when
    // the settings page becomes active. A second activation while busy
    // cannot submit a duplicate subscription.
    const checked = count('GET /v1/push');
    await page.evaluate(() => {
      fixture.permission.permission = 'default';
      fixture.permission.next = 'wait';
      window.dispatchEvent(new Event('focus'));
    });
    await until(() => count('GET /v1/push') > checked, 'Refresh permission after returning');
    // A server response may arrive before the browser resolves the push
    // registration and before the next accessible frame. Wait for both.
    await until(() => enable.isEnabled(), 'Permission control re-enabled after focus');
    await toggle();
    await page.waitForFunction(() => typeof window.accept === 'function');
    await shot('prompting');
    assert(await page.getByRole('button', { name: 'Enabling…' }).isDisabled());
    await toggle();
    await pause(300);
    assert.equal(await attempts(), 3);
    await page.evaluate(() => accept());
    await until(() => count('PUT /v1/push') === 1, 'Subscribe after a grant');
    await shot('subscribed');
    await page.touchscreen.tap(91, y);
    await until(
      () => relay.sent.some((e) => e.phone === name && e.notice.kind === 'test'),
      'Send test notice',
    );
    await shot('queued');
    await page.evaluate(() => {
      fixture.manager.rejectUnsubscribe = true;
    });
    await page.touchscreen.tap(260, y);
    await until(() => count('DELETE /v1/push') === 1, 'Revoke delivery on this device');
    await page.waitForFunction(() => log.includes('unsubscribe'));
    await shot('revoked');
    await page.evaluate(() => {
      fixture.manager.rejectUnsubscribe = false;
    });
    await permission('granted');
    await toggle();
    await until(() => count('PUT /v1/push') === 2, 'Re-enable after local cleanup failure');
    await shot('enabled-again');
    assert.equal(await attempts(), 4);
    assert.equal(count('POST /v1/push/test'), 1);
    assert.equal(relay.sent.filter((e) => e.notice.kind === 'test').length, 1);

    const workerMessage = (valid) =>
      page.evaluate(
        ({ other, valid }) => {
          const source = valid ? fixture.current.active : { ...fixture.current.active };
          const event = Object.assign(new Event('message'), {
            source,
            origin: location.origin,
            data: { type: 'studio-notification-open', hash: '#conversation=' + other },
          });
          navigator.serviceWorker.dispatchEvent(event);
        },
        { other, valid },
      );
    await workerMessage(false);
    await pause(300);
    assert(!shown(other), 'Ignore messages from an unrelated registration');
    await workerMessage(true);
    await until(() => shown(other), 'Open a notification while in Settings');
    await shot('opened');
    assert(await saved());
    assert.equal(new URL(page.url()).hash, '');
    await page.waitForFunction(() => log.includes('close:10'));
    assert.equal(count('POST /v1/browser-session'), 1);

    // Expire only this fixture's session. Clearing the badge is a local
    // browser effect, not a provider call or a background send.
    await page.evaluate(() => {
      window.log.length = 0;
    });
    relay.advance(8 * 86400000);
    await until(() => requests.some((r) => r.status === 401), 'Retire the expired Viewer');
    await page.waitForFunction(() => log.includes('badge:0'));
    await shot('expired');
    const views = count('POST /v1/notification-view');
    await workerMessage(true);
    await page.keyboard.press('Control+,');
    await pause(350);
    assert.equal(count('POST /v1/notification-view'), views);
    assert.equal(count('PUT /v1/push'), 2);
    assert.equal(count('POST /v1/push/test'), 1);
    console.log(
      name,
      'paired release UI, permission, opt-in, test, disable, re-enable, click and expiry passed',
    );
    assert.deepEqual(errors, []);
  } catch (error) {
    await page.screenshot({ path: join(dir, name + '-failure.png'), scale: 'css' }).catch(() => {});
    console.log(name, [
      ...new Set(requests.map((r) => r.key.replace(/[a-f0-9-]{24,}/gi, '#') + ' ' + r.status)),
    ]);
    throw error;
  } finally {
    await browser.close();
    await relay.close();
  }
}

for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  await app(engine);
}
