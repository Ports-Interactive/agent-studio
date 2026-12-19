// Real private-desktop GPUI + two independent release preview viewers.
// All HTTP is intercepted at the fixture origin or sent to loopback.
// Permissions, push subscriptions, user-visible delivery and badges are inert.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { launch } from './phone.mjs';
import { alertContext, files, routes } from './alert-fixture.mjs';
import { localRelay, origin, path, code } from '../alerts/tests/local-push.mjs';
import { synthetic } from '../alerts/tests/push.mjs';

const viewPath = 'POST /v1/notification-view';

async function waitFor(test, label) {
  for (const end = Date.now() + 35_000; Date.now() < end;) {
    if (await test()) return;
    await pause(65);
  }
  throw Error(label);
}

async function phone(server, engine, chat, other, out, browsers) {
  const name = engine.name();
  const browser = await launch(engine);
  browsers.push(browser);
  const context = await alertContext(browser);
  const records = [],
    errors = [];
  await server.serve(context, files, routes, (key, status, view) => {
    if (key === viewPath) records.push({ status, view });
  });
  const page = await context.newPage();
  page.on('pageerror', (e) => errors.push(e.name));
  await page.addInitScript(synthetic, { chat, other, subscription: server.device(name) });
  const device = randomUUID();
  const headers = { 'x-environment-id': device, 'x-workspace-id': 'owner' };
  await page.goto(origin + path + 'prepare.html');
  await page.evaluate(
    async ({ device, code }) => {
      localStorage.setItem('studio-gpui.device', device);
      const response = await fetch('/v1/browser-session', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ environmentId: device, token: code }),
      });
      if (!response.ok) throw Error('Cannot pair synthetic browser');
    },
    { device, code },
  );
  const latest = () => records.findLast((r) => r.status === 200)?.view;
  const seen = (id, after = 0) =>
    waitFor(
      () => latest()?.conversationId === id && latest()?.revision > after,
      name + ' did not publish its foreground conversation',
    );
  const badge = (count) =>
    waitFor(
      () =>
        page.evaluate(
          (n) => window.log.findLast((l) => l.startsWith('badge:')) === 'badge:' + n,
          count,
        ),
      name + ' pending badge ' + count,
    );
  const open = async (id) => {
    const old = latest().revision;
    await page.evaluate((id) => {
      location.hash = '#conversation=' + id;
    }, id);
    await seen(id, old);
    assert.equal(new URL(page.url()).hash, '');
  };
  const blur = async () => {
    const old = latest().revision;
    await page.evaluate(() => window.dispatchEvent(new Event('blur')));
    await seen(null, old);
  };
  const challenge = async (body) =>
    page.evaluate(
      async ({ lease, headers }) => {
        const response = await fetch('/v1/notification-view', {
          method: 'POST',
          headers: { ...headers, 'content-type': 'application/json' },
          body: JSON.stringify(lease),
        });
        if (response.status !== 200) throw Error('Expected an authenticated notification view');
      },
      { lease: body, headers },
    );
  const shot = async (stage) =>
    page.screenshot({ path: join(out, name + '-' + stage + '.png'), scale: 'css' });
  const offline = async (value) => {
    const route = origin + '/v1/**';
    if (value) {
      let attempts = 0;
      await context.route(route, (request) => {
        attempts++;
        return request.abort('internetdisconnected');
      });
      await waitFor(() => attempts > 0, name + ' did not lose its relay connection');
    } else await context.unroute(route);
  };
  const alerts = async (entries) =>
    page.evaluate((entries) => {
      window.log.length = 0;
      fixture.current.alerts = entries;
    }, entries);
  const freshBadges = () =>
    page.evaluate(() => {
      for (let i = log.length - 1; i >= 0; i--) if (log[i].startsWith('badge:')) log.splice(i, 1);
    });
  const closes = () => page.evaluate(() => log.filter((k) => k.startsWith('close:')));
  await page.goto(origin + path + '#conversation=' + chat);
  await page.waitForFunction(() => document.documentElement.dataset.ready === 'true');
  await seen(chat);
  assert.equal(new URL(page.url()).hash, '');
  await badge(3);
  // Permission and opt-in UI have their own release scenario. Here the
  // isolated PushManager is preconfigured using the actual local relay.
  await page.evaluate(async (headers) => {
    if (window.studioFrame || !studioAlerts.supported() || window.studioHost.inspecting())
      throw Error('Expected the guarded release preview');
    const res = await fetch('/v1/push', { headers });
    const state = await res.json();
    if (!res.ok || state.enabled) throw Error('Expected a new synthetic phone');
    fixture.permission.permission = 'granted';
    const sub = await studioAlerts.subscribe(fixture.current, state.publicKey);
    const saved = await fetch('/v1/push', {
      method: 'PUT',
      headers: { ...headers, 'content-type': 'application/json' },
      body: JSON.stringify(sub.toJSON()),
    });
    if (!saved.ok) throw Error('Cannot opt in with isolated subscription');
    fixture.current.alerts = [];
  }, headers);
  const barrier = async () => {
    const before = server.sent.length;
    await page.evaluate(async (headers) => {
      const response = await fetch('/v1/push/test', { method: 'POST', headers });
      if (!response.ok) throw Error('Cannot flush simulated push sink');
    }, headers);
    await waitFor(
      () => server.sent.slice(before).some((e) => e.phone === name && e.notice.kind === 'test'),
      'No test receipt from simulated sender',
    );
  };
  const check = () => {
    assert.deepEqual(errors, []);
    assert(records.every((r) => r.status === 200 && r.view));
    const views = records.map((r) => r.view);
    assert(views.length > 1);
    assert(views.every((v) => v.viewId === latest().viewId));
  };
  await shot('foreground');
  return {
    name,
    latest,
    seen,
    badge,
    freshBadges,
    open,
    blur,
    challenge,
    offline,
    alerts,
    closes,
    shot,
    barrier,
    check,
  };
}

export async function coordination(desktop) {
  const server = await localRelay({ realtime: true });
  const browsers = [];
  try {
    await desktop.pair(server);
    await desktop.until(
      (s) => s.relay === 'Connected' && s.sync.synced && !s.saving,
      'Desktop connected to local relay',
    );
    await waitFor(
      () => server.views.some((v) => v.conversationId === null),
      'Desktop initial notification view',
    );
    const native = server.views[0].viewId;
    const shown = (id) =>
      waitFor(
        () => server.views.findLast((v) => v.viewId === native)?.conversationId === id,
        'Desktop did not change conversation lease',
      );
    const [one, two, desk, monitored] = Array.from({ length: 4 }, () => randomUUID());
    const rows = new Map();
    const update = async (...ids) => {
      const upsert = ids.map((id) => {
        const next = server.chat(id, 'Isolated reply');
        // A remote connection not installed here. Older desktop rows with
        // no connection ID are intentionally treated as local instead.
        if (id === monitored) next.settings.connectionId = randomUUID();
        next.updatedAt = next.createdAt = next.messages[0].createdAt = new Date().toISOString();
        const prior = rows.get(id);
        if (prior) {
          next.createdAt = prior.createdAt;
          next.messages.unshift(...prior.messages);
        }
        rows.set(id, next);
        return next;
      });
      const { revision } = await server.host.call('v1/state/revision');
      const result = await server.host.call('v1/state/patch', { revision, upsert });
      assert(result.revision > revision);
    };
    const delivered = () => server.sent.filter((e) => e.notice.kind !== 'test');
    const mark = (s, id, glyph, dot) =>
      s.controls['nav-status/' + id + '/' + glyph + '/none/0/0/' + Number(dot)];
    await update(one, two, desk);
    await desktop.until(
      (s) => s.chats === 3 && s.alerts.pending === 3 && !s.saving,
      'Three pending replies reached the desktop',
    );
    await desktop.press('open-' + desk);
    await shown(desk);
    await desktop.shot('desktop-foreground');

    const a = await phone(server, chromium, one, two, desktop.out, browsers);
    const b = await phone(server, webkit, two, one, desktop.out, browsers);
    assert.equal(new Set([a.latest().viewId, b.latest().viewId, native]).size, 3);
    await a.barrier();
    await b.barrier();
    // Renewed leases suppress the respective replies on every device.
    const prev = a.latest().revision;
    await a.seen(one, prev);
    await update(one, two, desk);
    server.advance(21_000);
    await b.barrier();
    assert.deepEqual(delivered(), []);
    await desktop.press('nav-add');
    await shown(null);

    // A browser that hides, then loses connectivity, no longer owns
    // this chat. Reordering its old foreground update must not renew it.
    const former = a.latest();
    await a.blur();
    await a.challenge(former);
    await a.offline(true);
    await update(one);
    server.advance(21_000);
    await b.barrier();
    await waitFor(
      () => delivered().length >= 2,
      'Every subscribed device receives the background reply',
    );
    const first = delivered();
    assert.deepEqual(first.map((e) => e.phone).sort(), ['chromium', 'webkit']);
    assert(
      first.every(
        (e) =>
          e.notice.conversationId === one &&
          e.notice.pendingCount === 3 &&
          e.notice.kind === 'complete',
      ),
    );
    // Only alerts older than this reading on the desktop may be withdrawn.
    const sent = new Map(first.map((e) => [e.phone, e.notice.sentAt]));
    for (const p of [a, b]) {
      const at = sent.get(p.name);
      await p.alerts([
        [one, at],
        [one, at + 86400000],
        [randomUUID(), at - 1],
      ]);
    }
    await desktop.until(
      (s) => s.alerts.unseen.includes(one),
      'Unseen after the desktop left the conversation',
    );
    await desktop.press('open-' + one);
    await shown(one);
    await desktop.until(
      (s) => !s.alerts.unseen.includes(one) && s.alerts.pending === 3,
      'Opening clears the dot, not the pending count',
    );
    await b.seen(two, b.latest().revision);
    await waitFor(
      async () => (await b.closes()).length,
      'Reading elsewhere retracts the online phone alert',
    );
    assert.deepEqual(await a.closes(), []);
    await a.offline(false);
    await waitFor(
      async () => (await a.closes()).length,
      'The disconnected phone receives the same receipt on return',
    );
    await a.seen(null, former.revision);
    for (const p of [a, b]) {
      assert.deepEqual(await p.closes(), ['close:' + sent.get(p.name)]);
      await p.shot('read-elsewhere');
    }
    // Reconnect and read during the hold, with a new foreground owner.
    await desktop.press('nav-add');
    await shown(null);
    await update(one);
    await b.open(one);
    await b.blur();
    server.advance(21_000);
    await b.barrier();
    assert.equal(delivered().length, 2);

    // The real relay also keeps monitored replies out of pending and
    // delivery, including when their computer goes offline.
    const monitor = (start) =>
      server.host.call('v1/heartbeat', {
        environmentId: server.host.environment,
        connections: [],
        running: [],
        monitoring: start ? [monitored] : [],
        start: randomUUID(),
      });
    await monitor(true);
    await update(monitored);
    await desktop.until(
      (s) =>
        s.chats === 4 &&
        s.alerts.pending === 3 &&
        !s.saving &&
        mark(s, monitored, 'monitor', false),
      'Hold monitored completion',
    );
    server.advance(21_000);
    await b.barrier();
    await b.seen(null, b.latest().revision);
    assert.equal(delivered().length, 2);
    await a.badge(3);
    await b.badge(3);
    await monitor(false);
    await desktop.until(
      (s) =>
        s.alerts.pending === 4 &&
        s.alerts.unseen.includes(monitored) &&
        mark(s, monitored, 'none', true),
      'Monitor released exactly once',
    );
    await a.badge(4);
    await b.badge(4);
    server.advance(21_000);
    await b.barrier();
    await waitFor(() => delivered().length >= 4, 'The released monitor notifies both devices');
    await b.barrier();
    assert.equal(delivered().length, 4);
    assert.deepEqual(
      delivered()
        .slice(2)
        .map((e) => e.phone)
        .sort(),
      ['chromium', 'webkit'],
    );
    assert(
      delivered()
        .slice(2)
        .every((e) => e.notice.conversationId === monitored && e.notice.pendingCount === 4),
    );
    await desktop.shot('desktop-monitor-released');

    // No continuation can wake the window for a plan switched off. The
    // badge should still track its actual reset without a chat mutation.
    const limited = server.chat(randomUUID(), 'Limited chat');
    const reset = Date.now() + 20_000;
    limited.updatedAt = limited.createdAt = new Date().toISOString();
    Object.assign(limited.messages[0], {
      status: 'error',
      error: 'Limit reached.',
      createdAt: limited.createdAt,
      usageLimit: { revision: 1, text: 'Limit reached.' },
      autoContinue: {
        off: true,
        changedAt: limited.createdAt,
        at: new Date(reset + 60_000).toISOString(),
      },
    });
    await a.freshBadges();
    await b.freshBadges();
    const { revision } = await server.host.call('v1/state/revision');
    const after = await server.host.call('v1/state/patch', { revision, upsert: [limited] });
    await desktop.until(
      (s) =>
        s.chats === 5 && s.alerts.pending === 4 && !s.saving && mark(s, limited.id, 'limit', false),
      'Exclude limited chat before reset',
    );
    await a.badge(4);
    await b.badge(4);
    await desktop.shot('desktop-limit-held');
    assert(Date.now() < reset, 'The synthetic limit was observed before its reset');
    await desktop.until(
      (s) => s.alerts.pending === 5 && s.chats === 5 && mark(s, limited.id, 'none', true),
      'Reset badge without a scheduled continuation',
      35_000,
    );
    assert(Date.now() >= reset, 'No early badge');
    await a.badge(5);
    await b.badge(5);
    assert.equal(
      (await server.host.call('v1/state/revision')).revision,
      after.revision,
      'No conversation change was needed',
    );
    await desktop.shot('desktop-limit-reset');
    a.check();
    b.check();
    console.log(
      'Three foreground owners, reversed lease, simulated delivery, offline withdrawal, Monitor restart, pending badges, per-window dots and an idle quota reset passed.',
    );
  } finally {
    for (const browser of browsers) await browser.close();
    await server.close();
  }
}
