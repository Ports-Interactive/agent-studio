// No browser, network, system notification or real subscription is used.
import assert from 'node:assert/strict';
import { runInNewContext } from 'node:vm';
import { buildAlerts, includePush, integrity } from '../build.mjs';

const release = await buildAlerts(true);
const preview = await buildAlerts();
const root = 'https://viewer.invalid/apps/gpui/';
const chat = '534b344c-3dfe-4083-b06d-e04f7486e9b5';
const flow = '8d5ab6aa-6833-4d12-a4fc-38490def63c9';
const other = '298fe841-0876-4d15-a5c2-b260dd33ef84';

assert.equal(preview.worker, '');
assert.equal(includePush(['--release'], '0'), false);
assert.equal(includePush([], '1'), true);
assert.throws(() => includePush([], 'yes'));
assert.equal(includePush([], undefined), process.env.STUDIO_GPUI_PUSH === '1');
if (process.env.STUDIO_GPUI_PUSH === undefined) assert.equal(includePush(['--release']), true);
for (const name of [
  'sw.js',
  'v1/state',
  '/v1/x.js',
  'file.js?private=1',
  '../too.html',
  'https://elsewhere/asset.js',
])
  assert.throws(() => integrity(name, Buffer.alloc(0)));

function setup(scope = root, secure = true) {
  const log = [];
  const shown = [];
  const windows = [];
  const events = {};
  let reject = false;
  const add = (title, options) => {
    const item = {
      ...options,
      title,
      closed: false,
      close: () => {
        item.closed = true;
        log.push('close:' + title);
      },
    };
    shown.push(item);
    return item;
  };
  const self = {
    addEventListener: (name, fn) => (events[name] = fn),
    registration: {
      scope,
      showNotification: async (title, options) => {
        if (reject) throw Error('Simulated notification refusal');
        log.push('show:' + title);
        add(title, options);
      },
      getNotifications: async () => shown.filter((e) => !e.closed),
    },
    clients: {
      matchAll: async (options) => {
        assert.equal(options.type, 'window');
        assert.equal(options.includeUncontrolled, true);
        return windows;
      },
      openWindow: async (url) => log.push('open:' + url),
    },
    navigator: {
      setAppBadge: async (count) => log.push('badge:' + count),
      clearAppBadge: async () => log.push('clear'),
    },
  };
  runInNewContext(release.worker, { self, URL, isSecureContext: secure });
  const dispatch = (name, data) => {
    let result;
    events[name]({
      ...data,
      waitUntil: (promise) => {
        result = promise;
      },
    });
    assert.ok(result, 'event lifetime was not extended');
    return result;
  };
  const push = (data) =>
    dispatch('push', {
      data: {
        json: () => {
          if (data === undefined) throw Error('no payload');
          return data;
        },
      },
    });
  const click = (notification) => dispatch('notificationclick', { notification });
  return {
    log,
    events,
    shown,
    windows,
    add,
    push,
    click,
    deny: (denied) => {
      reject = denied;
    },
  };
}

for (const origin of [
  'http://viewer.invalid/',
  'https://localhost/',
  'https://127.99.1.2/',
  'https://[::1]/',
  'https://viewer.invalid/v1/',
])
  assert.deepEqual(setup(origin).events, {});
assert.deepEqual(setup(root, false).events, {});

{
  const fixture = setup();
  const { push, add, log, shown } = fixture;
  const old = add('previous', { tag: 'same' });
  const stale = add('read elsewhere', { data: { conversationId: other, sentAt: 15 } });
  const fresh = add('newer', { data: { conversationId: other, sentAt: 16 } });
  await push({
    kind: 'attention',
    tag: 'same',
    pendingCount: 3,
    title: '  A\n\u202bprivate   title ',
    body: '\u200fWhich\n one?',
    conversationId: chat,
    sentAt: 99,
    close: [
      [other, 15],
      [chat, 100],
    ],
  });
  assert.ok(old.closed && stale.closed);
  assert.ok(!fresh.closed);
  assert.ok(log.indexOf('show:A private title') < log.indexOf('close:previous'));
  assert.ok(log.includes('badge:3'));
  const notice = shown.at(-1);
  assert.ok(!notice.closed);
  assert.equal(notice.renotify, true);
  assert.equal(notice.body, 'Which one?');
  assert.equal(notice.icon, root + 'icon-192.png');
  assert.equal(notice.data.conversationId, chat);
  assert.equal(notice.data.sentAt, 99);
  await push({ kind: 'complete', tag: 'same', pendingCount: 0, body: '😀'.repeat(500) });
  assert.ok(notice.closed);
  assert.ok(log.includes('clear'));
  assert.equal(Array.from(shown.at(-1).body).length, 180);
  assert.ok(shown.at(-1).body.endsWith('…'));
  await push({ kind: 'test', title: 'Ignored', body: 'Ignored', pendingCount: -1 });
  assert.equal(shown.at(-1).title, 'Notifications are ready');
  assert.ok(!log.includes('badge:-1'));
  await push();
  assert.equal(shown.at(-1).title, 'Reply ready');
  await push({ kind: 'unknown', conversationId: chat, title: 'Ignored' });
  assert.equal(shown.at(-1).data.conversationId, undefined);
  assert.equal(shown.at(-1).title, 'Reply ready');
  fixture.deny(true);
  await assert.rejects(push({ kind: 'test' }));
  fixture.deny(false);
  await Promise.all([
    push({ kind: 'attention', tag: 'one', pendingCount: 1, title: 'First' }),
    push({ kind: 'complete', tag: 'one', pendingCount: 2, title: 'Last' }),
  ]);
  assert.equal(shown.at(-1).title, 'Last');
  assert.ok(!shown.at(-1).closed && shown.at(-2).closed);
  assert.deepEqual(log.filter((v) => v.startsWith('badge:')).slice(-2), ['badge:1', 'badge:2']);
}

{
  const { push, click, windows, log, shown } = setup();
  const tab = (url, frameType = 'top-level') => ({
    url,
    frameType,
    postMessage: (message) => log.push([url, message.type, message.hash]),
    focus: async () => log.push('focus:' + url),
  });
  windows.push(
    tab(new URL(root).origin + '/'),
    tab(root + 'surface-page.html'),
    tab(root + '?qa=1'),
    tab(root + '../other/'),
    tab(root, 'nested'),
    tab('https://elsewhere.invalid/apps/gpui/'),
  );
  await push({ kind: 'complete', conversationId: chat });
  await click(shown.at(-1));
  assert.ok(shown.at(-1).closed);
  assert.equal(log.at(-1), 'open:' + root + '#conversation=' + chat);
  windows.push(tab(root + 'index.html'));
  await push({ kind: 'error', workflowId: flow, tag: 'workflow' });
  await click(shown.at(-1));
  assert.deepEqual(log.at(-2), [
    root + 'index.html',
    'studio-notification-open',
    '#workflow=' + flow,
  ]);
  assert.equal(log.at(-1), 'focus:' + root + 'index.html');
  windows.length = 0;
  await click({
    data: { conversationId: 'https://redirect.invalid/', workflowId: '#not-a-run' },
    close() {},
  });
  assert.equal(log.at(-1), 'open:' + root);
}

// Same-origin release, debug, QA and loopback checks use only synthetic bindings.
function bridge(bundle, href, safe = true) {
  const location = new URL(href);
  const hooks = {};
  const own = { scope: root, active: { scriptURL: root + 'sw.js' } };
  let current = own;
  let effects = 0;
  const window = {
    Notification: {
      permission: 'default',
      requestPermission: () => {
        effects++;
        return Promise.resolve('granted');
      },
    },
    PushManager: {},
    addEventListener: (name, callback) => (hooks[name] = callback),
    removeEventListener: (name) => {
      delete hooks[name];
    },
  };
  const navigator = {
    serviceWorker: {
      getRegistration: async () => current,
      addEventListener: (name, callback) => (hooks[name] = callback),
    },
    setAppBadge: async () => effects++,
    clearAppBadge: async () => effects++,
  };
  runInNewContext(bundle.page, {
    window,
    navigator,
    document: { ...window, visibilityState: 'visible', hasFocus: () => true },
    Notification: window.Notification,
    URL,
    Promise,
    queueMicrotask,
    location,
    isSecureContext: safe,
  });
  return {
    api: window.studioAlerts,
    hooks,
    effects: () => effects,
    own,
    set: (value) => {
      current = value;
    },
  };
}
for (const args of [
  [preview, root],
  [release, root, false],
  [release, root + '?qa=1'],
  [release, root + '?demo=1'],
  [release, 'https://localhost/'],
]) {
  const { api, effects } = bridge(...args);
  assert.equal(api.supported(), false);
  assert.equal(await api.registration(), null);
  await assert.rejects(api.request_permission());
  await assert.rejects(api.subscribe({}, ''));
  await assert.rejects(api.unsubscribe({}));
  api.badge(3);
  await Promise.resolve();
  assert.equal(effects(), 0);
}
{
  const { api, own, hooks, set } = bridge(release, root);
  assert.equal(api.supported(), true);
  assert.equal(await api.registration(), own);
  set({ scope: root, active: { scriptURL: root + 'other.js' } });
  assert.equal(await api.registration(), null);
  set({ ...own, scope: new URL(root).origin + '/' });
  assert.equal(await api.registration(), null);
  set(own);
  const clicks = [];
  const message = (source, origin = new URL(root).origin) =>
    hooks.message({
      origin,
      source,
      data: { type: 'studio-notification-open', hash: '#conversation=' + chat },
    });
  await message(own.active);
  const stop = api.listen((name, value) => {
    if (name === 'open') clicks.push(value);
  });
  await Promise.resolve();
  assert.deepEqual(clicks, ['#conversation=' + chat]);
  await message(own.active, 'https://elsewhere.invalid');
  await message({ scriptURL: own.active.scriptURL });
  assert.equal(clicks.length, 1);
  await message(own.active);
  assert.equal(clicks.length, 2);
  const delayed = Promise.withResolvers();
  const notices = Promise.withResolvers();
  set(delayed.promise);
  const held = message(own.active);
  api.showing(chat);
  const close = api.close({ ...own, getNotifications: () => notices.promise }, chat, '[]');
  stop();
  assert.equal(hooks.focus, undefined);
  set(own);
  // Drop a click that began in the retired session, and do not queue
  // post-logout events for an unrelated pairing.
  await message(own.active);
  const replacement = [];
  const done = api.listen((name, value) => {
    if (name === 'open') replacement.push(value);
  });
  // Even a replacement workspace showing the same chat ID is a new owner.
  api.showing(chat);
  let closed = 0;
  delayed.resolve(own);
  notices.resolve([
    {
      data: { conversationId: chat },
      close() {
        closed++;
      },
    },
  ]);
  await Promise.all([held, close]);
  await Promise.resolve();
  assert.deepEqual(replacement, []);
  assert.equal(closed, 0);
  await message(own.active);
  assert.deepEqual(replacement, ['#conversation=' + chat]);
  done();
}
console.log(
  'Push and click lifetimes, stale alerts, scope isolation and inert preview passed using synthetic APIs.',
);
