import assert from 'node:assert/strict';

const origin = 'https://viewer.invalid';
const root = '/nested/viewer/';
const device = 'a29353b7-822f-4c6d-a498-c2cdb25184df';
const instanceId = 'acfd41d6-20b3-4372-876d-d93ca73dd289';
const chat = '534b344c-3dfe-4083-b06d-e04f7486e9b5';
const other = '298fe841-0876-4d15-a5c2-b260dd33ef84';

// All browser objects used by the release bundle are local plain objects.
// The test context also has serviceWorkers disabled and every route mocked.
export function synthetic({ chat, other, subscription }) {
  if (window.top !== window) return;
  window.log = [];
  const permission = {
    permission: 'default',
    next: 'granted',
    requestPermission() {
      log.push('request');
      if (this.next === 'reject')
        return Promise.reject(
          new DOMException('Synthetic permission rejection', 'NotAllowedError'),
        );
      if (this.next === 'wait')
        return new Promise((resolve) => {
          window.accept = () => {
            this.permission = 'granted';
            resolve(this.permission);
          };
        });
      this.permission = this.next;
      return Promise.resolve(this.permission);
    },
  };
  const manager = {
    sub: null,
    async getSubscription() {
      log.push('subscription');
      return this.sub;
    },
    async subscribe(options) {
      if (!options.userVisibleOnly || options.applicationServerKey?.length !== 65)
        throw Error('Invalid options');
      log.push('subscribe');
      this.sub = {
        options: { applicationServerKey: options.applicationServerKey.buffer },
        toJSON() {
          return subscription ?? { synthetic: true };
        },
        async unsubscribe() {
          log.push('unsubscribe');
          if (manager.rejectUnsubscribe) throw Error('Simulated browser unsubscribe failure');
          manager.sub = null;
          return true;
        },
      };
      return this.sub;
    },
  };
  const messages = new EventTarget();
  const current = {
    scope: new URL('./', location.href).href,
    active: { scriptURL: new URL('sw.js', location.href).href },
    pushManager: manager,
    async getNotifications() {
      return (
        current.alerts ?? [
          [chat, 99],
          [other, 10],
          [other, 11],
        ]
      ).map(([conversationId, sentAt]) => ({
        data: { conversationId, sentAt },
        close() {
          log.push('close:' + sentAt);
        },
      }));
    },
  };
  messages.getRegistration = async (scope) => {
    if (scope !== new URL('./', location.href).href) throw Error('Wrong registration');
    if (current.delay) {
      current.delayed = true;
      await current.delay;
    }
    return current;
  };
  messages.register = async () => current;
  const set = (object, name, value) =>
    Object.defineProperty(object, name, { value, configurable: false });
  set(window, 'Notification', permission);
  set(window, 'PushManager', class {});
  set(navigator, 'serviceWorker', messages);
  set(navigator, 'setAppBadge', async (n) => {
    if (n === 3) await new Promise((resolve) => setTimeout(resolve, 25));
    log.push('badge:' + n);
  });
  set(navigator, 'clearAppBadge', async () => log.push('badge:0'));
  window.fixture = { permission, manager, current, worker: messages };
  const fetch = window.fetch.bind(window);
  set(window, 'fetch', (request, init) => {
    if (subscription) {
      const url = new URL(request instanceof Request ? request.url : request, location.href);
      const credentials =
        init?.credentials ?? (request instanceof Request ? request.credentials : 'same-origin');
      if (
        url.pathname.startsWith('/v1/') &&
        (url.origin !== location.origin || credentials !== 'same-origin')
      ) {
        throw Error('Expected same-origin session request');
      }
    }
    if (request instanceof Request)
      log.push(
        request.method +
          ' ' +
          new URL(request.url).pathname +
          (request.keepalive ? ' keepalive' : ''),
      );
    return fetch(request, init);
  });
}

export async function push(context, wasm, release, reference) {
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
          'import init,{Driver} from "./alerts.js";await init(); window.Driver=Driver;',
      ],
    ],
  ]);
  const bad = [],
    errors = [],
    leases = [];
  let enabled = false,
    queued = 0,
    registered = 0,
    key = 2;
  await context.route('**/*', async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const path = url.pathname;
    if (url.origin === origin) {
      if (path.startsWith(root)) {
        const resource = files.get(path.slice(root.length) || 'index.html');
        if (resource) return route.fulfill({ contentType: resource[0], body: resource[1] });
      }
      const api = request.method() + ' ' + path;
      const reply = (json) => route.fulfill({ json });
      if (api === 'GET /v1/browser-session')
        return reply({ workspaceId: 'owner', environmentId: device });
      if (api === 'GET /v1/state/revision')
        return reply({ workspaceId: 'owner', instanceId, revision: 1 });
      if (
        path.startsWith('/v1/') &&
        (request.headers()['x-environment-id'] !== device ||
          request.headers()['x-workspace-id'] !== 'owner')
      )
        bad.push('Wrong binding');
      if (api === 'POST /v1/notification-view') {
        leases.push(request.postDataJSON());
        return reply({ close: [[other, 10]] });
      }
      if (api === 'GET /v1/push') {
        const buffer = Buffer.alloc(65, key);
        buffer[0] = 4;
        return reply({
          enabled,
          publicKey: buffer.toString('base64url'),
          unavailable: false,
          deliveryFailed: false,
          ...(enabled ? { lastSent: 30 } : {}),
        });
      }
      if (api === 'PUT /v1/push') {
        if (JSON.stringify(request.postDataJSON()) !== '{"synthetic":true}')
          bad.push('Missing subscription');
        registered++;
        enabled = true;
        return reply({});
      }
      if (api === 'POST /v1/push/test' && enabled) {
        queued++;
        return reply({});
      }
      if (api === 'DELETE /v1/push') {
        enabled = false;
        return reply({});
      }
    }
    bad.push('Unexpected route: ' + request.method() + ' ' + path);
    return route.abort();
  });
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  page.on('pageerror', (error) => errors.push(error.message));
  await page.addInitScript(synthetic, { chat, other });
  await page.goto(origin + root);
  await page.waitForFunction(() => !!window.Driver);
  const transitions = await page.evaluate(async (data) => {
    const { compare_transitions } = await import('./alerts.js');
    return compare_transitions(data);
  }, reference);
  assert(transitions >= 168, 'Incomplete 1.x notification reference');
  console.log(transitions, 'notification, badge and unread transitions match 1.x');
  await page.evaluate(async (device) => {
    const disabled = new Driver(false);
    if (disabled.supported()) throw Error('Preview should be inert');
    await disabled.restore(device);
    await disabled.push('enable').then(
      () => {
        throw Error('Disabled operation');
      },
      () => {},
    );
    if (log.includes('request')) throw Error('Unexpected permission request');
    window.driver = new Driver(true);
    if (!driver.supported()) throw Error('Missing fixture support');
    await driver.restore(device);
    window.invoke = async (name) => {
      try {
        return JSON.parse(await driver.push(name));
      } catch (error) {
        return String(error);
      }
    };
    log.length = 0;
  }, device);
  const invoke = (action) => page.evaluate((action) => window.invoke(action), action);
  const log = () => page.evaluate(() => window.log);
  const blank = {
    enabled: false,
    permission: 'default',
    expired: false,
    deliveryFailed: false,
    unavailable: false,
    lastSent: null,
  };
  assert.deepEqual(await invoke('refresh'), blank);
  await page.evaluate(() => {
    fixture.permission.next = 'denied';
  });
  assert.match(await invoke('enable'), /blocked/);
  const attempts = (await log()).filter((x) => x === 'request').length;
  assert.match(await invoke('enable'), /blocked/);
  assert.equal((await log()).filter((x) => x === 'request').length, attempts);
  await page.evaluate(() => {
    // Changed by the user outside the app.
    fixture.permission.permission = 'default';
    fixture.permission.next = 'default';
  });
  assert.match(await invoke('enable'), /not enabled/);
  assert.equal(registered, 0);
  await page.evaluate(() => {
    fixture.permission.next = 'granted';
    fixture.current.scope = location.origin + '/';
  });
  assert.match(await invoke('enable'), /reopen/);
  assert.equal(registered, 0);
  await page.evaluate(() => {
    fixture.current.scope = location.href;
    fixture.current.waiting = {};
  });
  assert.match(await invoke('enable'), /reopen/);
  assert.equal(registered, 0);
  await page.evaluate(() => {
    delete fixture.current.waiting;
    log.length = 0;
    window.first = invoke('enable');
    if (log[0] !== 'request') throw Error('Lost user gesture');
    if (!driver.busy()) throw Error('Missing request guard');
    window.second = invoke('enable');
  });
  assert.match(await page.evaluate(() => second), /updated/);
  const on = { ...blank, enabled: true, permission: 'granted', lastSent: 30 };
  assert.deepEqual(await page.evaluate(() => first), on);
  assert.equal(registered, 1);
  assert.deepEqual(await invoke('test'), on);
  assert.equal(queued, 1);
  assert.deepEqual(await invoke('enable'), on);
  assert.equal((await log()).filter((x) => x === 'subscribe').length, 1);
  key++;
  assert.deepEqual(await invoke('refresh'), { ...on, enabled: false, expired: true });
  assert.deepEqual(await invoke('enable'), on);
  assert.equal((await log()).filter((x) => x === 'subscribe').length, 2);
  assert.ok((await log()).includes('unsubscribe'));
  await page.evaluate(() => {
    fixture.manager.sub = null;
  });
  assert.deepEqual(await invoke('refresh'), { ...on, enabled: false, expired: true });
  assert.deepEqual(await invoke('enable'), on);
  await page.evaluate(() => {
    log.length = 0;
  });
  assert.deepEqual(await invoke('disable'), { ...blank, permission: 'granted' });
  const disabled = await log();
  assert.ok(disabled.indexOf('DELETE /v1/push') >= 0);
  assert.ok(disabled.indexOf('unsubscribe') > disabled.indexOf('DELETE /v1/push'));
  assert.equal(enabled, false);
  await page.evaluate(async (id) => {
    log.length = 0;
    driver.badge(3);
    driver.badge(2);
    driver.badge(0);
    await driver.publish(id, true);
    await driver.publish(id, false);
  }, chat);
  await page.waitForFunction(
    () => log.includes('badge:0') && log.includes('close:99') && log.includes('close:10'),
  );
  const changes = await log();
  assert.deepEqual(
    changes.filter((x) => x.startsWith('badge:')),
    ['badge:3', 'badge:2', 'badge:0'],
  );
  assert.ok(!changes.includes('close:11'));
  assert.equal(changes.filter((x) => x.startsWith('POST /v1/notification-view')).length, 2);
  assert.equal(leases.length, 2);
  assert.equal(leases[0].conversationId, chat);
  assert.equal(leases[1].conversationId, null);
  assert.equal(leases[0].viewId, leases[1].viewId);
  assert.equal(leases[0].revision + 1, leases[1].revision);
  const count = registered;
  assert.match(
    await page.evaluate(async () => {
      fixture.permission.next = 'wait';
      log.length = 0;
      const stale = invoke('enable');
      driver.retire();
      accept();
      return stale;
    }),
    /workspace changed/,
  );
  assert.deepEqual(await log(), ['request']);
  assert.equal(registered, count);
  assert.deepEqual(errors, []);
  assert.deepEqual(bad, []);
}
