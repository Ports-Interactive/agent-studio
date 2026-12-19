// Two independent opted-in Wasm clients, the real temporary relay and a
// deterministic, in-memory substitute for the phone vendor. No OS API.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { localRelay, origin, path, code } from './local-push.mjs';
import { synthetic } from './push.mjs';

const routes = [
  '/v1/browser-session',
  '/v1/state/revision',
  '/v1/notification-view',
  '/v1/push',
  '/v1/push/test',
];

export async function live(browser, options, wasm, release) {
  const server = await localRelay();
  const files = new Map([
    ...wasm,
    [
      'index.html',
      [
        'text/html',
        '<!doctype html><meta charset="utf-8"><script type=module src="./app.js"></script>',
      ],
    ],
    [
      'app.js',
      [
        'text/javascript',
        release.page +
          'import init,{Driver} from "./alerts.js";await init();window.driver=new Driver(true);',
      ],
    ],
  ]);
  const chat = randomUUID(),
    other = randomUUID();
  const errors = [],
    contexts = [];
  async function phone(name) {
    const device = randomUUID();
    const context = await browser.newContext({ ...options, serviceWorkers: 'block' });
    contexts.push(context);
    const requests = [];
    await server.serve(context, files, routes, (key, status, view) =>
      requests.push({ key, status, view }),
    );
    const page = await context.newPage();
    page.setDefaultTimeout(20000);
    page.on('pageerror', (error) => errors.push(error.name));
    await page.addInitScript(synthetic, { chat, other, subscription: server.device(name) });
    await page.goto(origin + path);
    await page.waitForFunction(() => window.driver?.supported());
    await page.evaluate(() => {
      window.invoke = async (action) => {
        try {
          return JSON.parse(await driver.push(action));
        } catch (error) {
          return String(error);
        }
      };
    });
    const pair = () =>
      page.evaluate(({ device, code }) => driver.pair(device, code), { device, code });
    await pair();
    const invoke = (action) => page.evaluate((action) => invoke(action), action);
    const enabled = async (action) => (await invoke(action)).enabled;
    assert.equal(await enabled('refresh'), false);
    assert.equal(await enabled('enable'), true);
    assert.equal(
      requests.at(-1).key,
      'PUT /v1/push',
      'Apply the state committed by the server without a second request',
    );
    const read = (id, shown) =>
      page.evaluate(({ id, shown }) => driver.publish(id, shown), { id, shown });
    const connected = () => page.evaluate(() => driver.connected());
    const signOut = () => page.evaluate(() => driver.disconnect());
    const restore = () => page.evaluate((device) => driver.restore(device), device);
    return {
      page,
      name,
      requests,
      invoke,
      enabled,
      read,
      pair,
      connected,
      release: signOut,
      restore,
    };
  }
  const delivered = () => server.sent.filter((e) => e.notice.kind !== 'test');
  async function barrier(who) {
    const count = server.sent.length;
    assert(await who.enabled('test'));
    const matched = () =>
      server.sent.slice(count).find((e) => e.phone === who.name && e.notice.kind === 'test');
    for (const end = Date.now() + 10000; Date.now() < end && !matched();) await pause(35);
    assert(matched(), 'Test delivery did not reach the synthetic sender');
  }
  try {
    const a = await phone('A'),
      b = await phone('B');
    await barrier(a);
    assert.deepEqual(
      server.sent.map((e) => e.phone),
      ['A'],
    );
    await assert.rejects(server.host.call('v1/push'), /403/);
    // A temporary vendor outage is visible to the affected device only.
    // The relay retries the original item and clears the error on success.
    const sentA = () => server.sent.filter((e) => e.phone === 'A').length;
    server.failOnce.add('A');
    await a.invoke('test');
    const failure = await a.invoke('refresh');
    assert(failure.deliveryFailed && failure.enabled);
    assert.equal((await b.invoke('refresh')).deliveryFailed, false);
    server.advance(9000);
    await barrier(b);
    assert.equal(sentA(), 1);
    server.advance(1100);
    await barrier(b);
    assert.equal(sentA(), 2);
    assert.equal((await a.invoke('refresh')).deliveryFailed, false);
    await barrier(b);
    assert.equal(sentA(), 2);
    await a.read(chat, true);
    const current = server.chat(chat, 'Foreground');
    const background = server.chat(other, 'Held then read');
    await server.put([current, background]);
    await a.read(chat, false);
    server.advance(8000);
    await b.read(other, true);
    await b.read(other, false);
    server.advance(14000);
    await barrier(b);
    assert.deepEqual(delivered(), []);
    for (const p of [a, b]) {
      const [shown, hidden] = p.requests.filter((r) => r.view).map((r) => r.view);
      assert.equal(shown.viewId, hidden.viewId);
      assert.equal(shown.revision + 1, hidden.revision);
      assert.equal(hidden.conversationId, null);
    }
    assert.notEqual(
      a.requests.find((r) => r.view).view.viewId,
      b.requests.find((r) => r.view).view.viewId,
    );

    // No heartbeat for fifteen seconds expires the lease. A completed
    // reply then alerts both devices, with the same pending count.
    await a.read(chat, true);
    server.advance(16000);
    const next = server.chat(chat, 'After expiry');
    await server.put([next]);
    server.advance(19000);
    await barrier(a);
    assert.deepEqual(delivered(), []);
    server.advance(1100);
    await barrier(a);
    const first = delivered();
    assert.deepEqual(first.map((e) => e.phone).sort(), ['A', 'B']);
    for (const { notice } of first) {
      assert.equal(notice.pendingCount, 2);
      assert.equal(notice.kind, 'complete');
      assert.equal(notice.conversationId, chat);
      assert.equal(notice.title, next.title);
      assert.equal(notice.body, 'Completed synthetic work.');
    }
    await server.put([{ ...next, title: 'New name' }]);
    await barrier(a);
    assert.equal(delivered().length, 2);

    // A read on B returns to A as a timestamped withdrawal. Alerts
    // newer than the read, and unrelated conversations, must survive.
    const sentAt = first.find((e) => e.phone === 'A').notice.sentAt;
    await a.page.evaluate(
      ({ chat, other, sentAt }) => {
        log.length = 0;
        fixture.current.alerts = [
          [chat, sentAt],
          [chat, sentAt + 1],
          [other, sentAt - 1],
        ];
      },
      { chat, other, sentAt },
    );
    await b.read(chat, true);
    await a.read(chat, false);
    await a.page.waitForFunction((at) => log.includes('close:' + at), sentAt);
    await a.read(chat, false);
    assert.deepEqual(await a.page.evaluate(() => log.filter((s) => s.startsWith('close:'))), [
      'close:' + sentAt,
    ]);

    // Delivery was revoked at the relay even when removing the local
    // browser object failed. Keep the device off, and let it opt in again.
    await a.page.evaluate(() => {
      fixture.manager.rejectUnsubscribe = true;
    });
    const disabled = await a.invoke('disable');
    assert.equal(disabled.enabled, false);
    assert.match(disabled.warning, /subscription/);
    assert.equal(await a.enabled('refresh'), false);
    assert.equal(await b.enabled('refresh'), true);
    await a.page.evaluate(() => {
      fixture.manager.rejectUnsubscribe = false;
    });
    assert(await a.enabled('enable'));
    // A subscriber that returns a permanent rejection is dropped. No
    // other browser or conversation changes state because of this.
    server.gone.add('A');
    await a.invoke('test');
    assert.equal(await a.enabled('refresh'), false);
    assert.equal(await b.enabled('refresh'), true);
    await a.page.evaluate(() => {
      fixture.manager.sub = null;
    });
    assert(await a.enabled('enable'));

    // Registration can return after focus has moved to another window.
    // In this interval a new push for the old chat must survive. A fresh
    // foreground lease then closes it locally as usual.
    await a.page.evaluate((id) => {
      log.length = 0;
      fixture.current.alerts = [[id, 7001]];
      const get = fixture.current.getNotifications;
      fixture.current.getNotifications = async () => {
        const alerts = await get();
        fixture.current.getNotifications = get;
        fixture.current.checked = true;
        return alerts;
      };
      fixture.current.delay = new Promise((resolve) => {
        window.resumeRegistration = resolve;
      });
      fixture.current.delayed = false;
    }, other);
    await a.read(other, true);
    await a.page.waitForFunction(() => fixture.current.delayed);
    await a.read(other, false);
    await a.page.evaluate(() => {
      delete fixture.current.delay;
      window.resumeRegistration();
      fixture.current.delayed = false;
    });
    await a.page.waitForFunction(() => fixture.current.checked);
    assert.equal(await a.page.evaluate(() => log.includes('close:7001')), false);
    await a.read(other, true);
    await a.page.waitForFunction(() => log.includes('close:7001'));
    await a.read(other, false);

    // Session revocation during a hold removes the pending alert for A
    // without swallowing B's alert. A new login must opt in explicitly.
    server.advance(16000);
    await server.put([server.chat(other, 'During sign out')]);
    await a.release();
    assert.equal(await a.connected(), false);
    server.advance(22000);
    await barrier(b);
    assert.deepEqual(
      delivered()
        .slice(2)
        .map((e) => e.phone),
      ['B'],
    );
    await a.pair();
    assert.equal(await a.enabled('refresh'), false);
    // A delayed ServiceWorker registration from this pairing cannot
    // grant delivery to a replacement session on the same device.
    const subscriptions = () => a.requests.filter((r) => r.key === 'PUT /v1/push').length;
    const initial = subscriptions();
    await a.page.evaluate(() => {
      fixture.current.delay = new Promise((resolve) => {
        window.resumeRegistration = resolve;
      });
      window.previous = invoke('enable');
    });
    await a.page.waitForFunction(() => fixture.current.delayed);
    await a.release();
    await a.pair();
    const stale = await a.page.evaluate(() => {
      delete fixture.current.delay;
      window.resumeRegistration();
      return window.previous;
    });
    assert.match(stale, /workspace changed/);
    assert.equal(subscriptions(), initial);
    assert.equal(await a.enabled('refresh'), false);
    assert(await a.enabled('enable'));

    // Refresh B only as the seven-day session horizon passes.
    const day = 86400000;
    server.advance(6 * day);
    await b.restore();
    server.advance(2 * day);
    assert.equal(typeof (await a.invoke('refresh')), 'string');
    assert(!(await a.connected()));
    assert(await b.enabled('refresh'));
    await a.pair();
    assert.equal(await a.enabled('refresh'), false);
    assert(await a.enabled('enable'));
    await barrier(a);
    assert.equal(await a.enabled('disable'), false);
    assert.equal(await b.enabled('disable'), false);
    assert.deepEqual(errors, []);
  } finally {
    for (const ctx of contexts) await ctx.close();
    await server.close();
  }
}
