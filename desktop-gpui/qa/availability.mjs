// Run only against a temporary loopback relay. No provider or host service
// runs here. Only the synthetic computer's 1.x heartbeat changes.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { largeWorkspace, installation } from '../../tests/large-workspace.ts';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';
import { scroller } from './scroll.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const out = mkdtempSync(join(root, 'availability-'));
console.log(out);
const { fleet, conversations } = largeWorkspace();
const sample = conversations.find((c) => c.title === 'Long performance chat');
assert.equal(sample.messages.length, 34);
assert.equal(sample.settings.provider, 'claude');
assert.equal(sample.settings.model, 'opus');
assert.equal(installation.name, 'Desktop');

async function check(page, relay, host, engine, errors) {
  const shot = (phase) =>
    page.screenshot({ path: join(out, engine + '-' + phase + '.png'), scale: 'css' });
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
  const downloads = [];
  page.on('request', (request) => {
    const url = new URL(request.url());
    if (url.pathname.startsWith('/downloads/')) downloads.push(request.method());
  });
  // Let the page exercise mobile fallback help and a delayed one-shot
  // prompt, but never present a real platform installation prompt.
  await page.context().addInitScript(() => {
    window.addEventListener(
      'beforeinstallprompt',
      (event) => {
        if (event.isTrusted) {
          event.preventDefault();
          event.stopImmediatePropagation();
        }
      },
      true,
    );
  });
  await page.goto(relay.origin + '/?qa=1');
  const entry = await until(
    (s) => !s.ready && s.relay === 'Disconnected' && s.controls?.pair,
    'GPUI sign-in',
  );
  assert(!entry.controls.submit && !entry.controls['open-nav']);
  await tap('install');
  await tap('install-viewer');
  const help = await until((s) => s.sync.install.help, 'Home Screen instructions');
  assert(!help.controls['windows-installer'] && !help.sync.install.pending);
  await shot('before-sign-in');
  await tap('close-install');
  const [x, y, w] = (
    await until((s) => !s.controls['install-viewer'] && s.controls.pair, 'Return to sign-in')
  ).controls.pair;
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
  if (!loaded.controls['nav-search']) {
    await tap('open-nav');
    await until((s) => s.drawer && s.navigation.drawer.phase === 'rest', 'Open sidebar');
  }
  await tap('install');
  await page.evaluate(() => {
    const event = new Event('beforeinstallprompt', { cancelable: true });
    event.prompt = async () => {
      window.asked = true;
    };
    event.userChoice = Promise.resolve({ outcome: 'accepted' });
    window.dispatchEvent(event);
  });
  await tap('install-viewer');
  await until((s) => !s.controls['install-viewer'] && s.drawer, 'Return to drawer');
  await page.evaluate(() => {
    if (!window.asked) throw Error('Expected the synthetic prompt');
    window.dispatchEvent(new Event('appinstalled'));
  });
  await until(
    (s) => s.sync.install.installed && !s.controls.install && s.drawer,
    'Remove installed action',
  );
  assert.deepEqual(downloads, [], 'A phone should not request the Windows installer');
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
  const offline = async () => {
    const status = await until(
      (s) =>
        s.messages === 34 &&
        s.controls['offline-computer'] &&
        s.controls['offline-badge'] &&
        !s.controls.fix,
      'Desktop is offline',
    );
    // Probes inset to the padding box. Include each 1px border for sizing.
    const [left, top, width, height] = status.controls['offline-computer'];
    const [, y] = status.controls['composer-text'] ?? status.controls.expand;
    assert(
      Math.abs(left - 1 - 12) <= 1 && Math.abs(left + width + 1 - phone.viewport.width + 12) <= 1,
      'Warning has the same margins as the editor: ' + [left, width],
    );
    assert(
      top > 0 &&
        Math.abs(height + 2 - 36) <= 1 &&
        top + height + 1 <= y - 9 &&
        y < phone.viewport.height,
      'Separate warning above editor: ' + [top, height, y],
    );
    const [host, , hostWidth] = status.controls['location-0'];
    const [badge, , badgeWidth] = status.controls['offline-badge'];
    const [project] = status.controls['location-1'];
    assert(badge > host + hostWidth && badge + badgeWidth < project);
    assert(badgeWidth >= 41, 'The full Offline badge fits beside the computer');
    assert(
      status.controls['location-0-full'] && status.controls['location-1-full'],
      'Desktop and studio both fit',
    );
    assert(!status.sync.install.offline, 'The browser is online');
    return status;
  };
  const first = await offline();
  await shot('offline-host');
  const [x0, y0, , h0] = first.controls['location-0'];
  const [action] = first.controls['conversation-actions'];
  const right = (s) => s.controls['location-2'][0] + s.controls['location-2'][2];
  assert(
    action > 330 && right(first) > action && first.controls['location-2'][0] < action,
    'Part of the agent is visible at first: ' + [action, ...first.controls['location-2']],
  );
  const cdp = engine === 'chromium' && (await page.context().newCDPSession(page));
  const pan = async (sign) => {
    if (cdp) {
      const touch = (type, x) =>
        cdp.send('Input.dispatchTouchEvent', {
          type,
          touchPoints: x ? [{ x, y: y0 + h0 / 2 }] : [],
        });
      await touch('touchStart', 160 + 90 * sign);
      for (let n = 1; n <= 9; n++) {
        await touch('touchMove', 160 + (90 - 20 * n) * sign);
        await pause(20);
      }
      await pause(100);
      await touch('touchEnd');
    } else {
      // Playwright's WebKit port offers taps only. Dispatch the equivalent
      // pointer gesture over the visible picker strip.
      const state = async () => ({ controls: { strip: [x0, y0, action - x0 - 16, h0] } });
      await scroller({ state, page }, 'strip', true)(180 * sign);
    }
  };
  await pan(1);
  const shifted = await until((s) => right(s) <= action, 'Agent in reach');
  assert(shifted.controls['location-0'][0] < x0);
  assert.deepEqual(
    shifted.controls['conversation-actions'],
    first.controls['conversation-actions'],
  );
  assert(!shifted.drawer && !shifted.composition.agentOpen && shifted.draft === first.draft);
  await shot('offline-agent');
  await pan(-1);
  await until((s) => Math.abs(s.controls['location-0'][0] - x0) < 1, 'Desktop in reach again');
  if (cdp) await cdp.detach();
  await offline();
  const draft = 'Keep while offline';
  if (first.controls.expand) await tap('expand');
  await tap('composer-text');
  await page.keyboard.insertText(draft);
  const unchanged = (s) =>
    s.draft === draft.length && s.messages === 34 && !s.pendingSubmit && !s.running && !s.queue;
  const send = page.getByRole('button', { name: 'Send message', exact: true }).first();
  const disabled = async () => {
    await until((s) => unchanged(s) && !s.composition.send, 'Preserve unsent text');
    await send.waitFor();
    assert(await send.isDisabled());
    await tap('submit');
    await pause(250);
    assert(unchanged(await page.evaluate(() => window.studioFrame)));
  };
  await disabled();
  // The device is now reachable and needs login. Opening Connections
  // becomes meaningful only after the device has actually responded.
  await host.call('v1/heartbeat', {
    environmentId: installation.id,
    connections: [
      {
        connectionId: sample.settings.connectionId,
        installed: true,
        auth: 'login',
        version: '1.2.3',
        detail: 'Login fixture',
      },
    ],
    running: [],
  });
  await until(
    (s) =>
      s.messages === 34 &&
      s.controls.fix &&
      s.auth === 'login' &&
      !s.controls['offline-computer'] &&
      !s.controls['offline-badge'],
    'Login required',
  );
  await disabled();
  await shot('needs-login');
  await host.call('v1/heartbeat', {
    environmentId: installation.id,
    connections: [
      { connectionId: sample.settings.connectionId, installed: true, auth: 'ready', version: '1.2.3', detail: 'Ready fixture' },
    ],
    running: [],
  });
  await until((s) => unchanged(s) && s.auth === 'ready' && s.composition.send, 'Ready to send');
  assert(await send.isEnabled());
  relay.advance(180000);
  await offline();
  await disabled();
  await shot('expired');

  // The workspace is still paired. Hold an install prompt open in a
  // narrow second tab until the session expires, then deliver its result.
  // The prompt is scoped to the page and the first tab saw appinstalled.
  const installedTab = page;
  page = await page.context().newPage();
  page.on('pageerror', (e) => errors.push(e.name));
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto(relay.origin + '/?qa=1');
  const restored = await until(
    (s) => s.ready && s.chats === conversations.length,
    'Restore second tab',
  );
  if (!restored.drawer) await tap('open-nav');
  await until(
    (s) => s.drawer && s.navigation.drawer.phase === 'rest',
    'Show install in narrow sidebar',
  );
  await tap('install');
  await tap('install-viewer');
  const narrow = await until((s) => s.sync.install.help, 'Home Screen instructions at 320px');
  const [left, top, width, height] = narrow.controls['install-dialog'];
  assert(
    Math.abs(left - 1 - 16) <= 1 && Math.abs(width + 2 - 288) <= 1 && top > 0 && top + height < 568,
  );
  assert(!narrow.controls['windows-installer']);
  await shot('narrow-help');
  await page.evaluate(() => {
    const event = new Event('beforeinstallprompt', { cancelable: true });
    event.prompt = async () => {};
    event.userChoice = new Promise((resolve, reject) => {
      window.retired = () => reject(Error('Retired installation prompt'));
    });
    window.dispatchEvent(event);
  });
  await until((s) => !s.sync.install.help && s.controls['install-viewer'], 'Delayed prompt');
  await tap('install-viewer');
  await until((s) => s.sync.install.prompting, 'Outstanding prompt');
  relay.advance(8 * 86400000);
  const retired = (s) =>
    !s.ready &&
    s.controls.pair &&
    !s.controls['install-viewer'] &&
    !s.chats &&
    !s.draft &&
    !s.sync.install.prompting &&
    !s.sync.install.failed;
  await until(retired, 'Retire the paired dialog on expiry');
  await page.evaluate(() => window.retired());
  await pause(200);
  assert(retired(await page.evaluate(() => window.studioFrame)));
  await tap('install');
  await tap('install-viewer');
  await until(
    (s) => !s.ready && !s.sync.install.failed && s.sync.install.help,
    'Recover public installation',
  );
  await shot('after-expiry');
  await installedTab.bringToFront();
  await installedTab.waitForFunction(() => {
    const s = window.studioFrame;
    return !s.ready && !s.controls.install && !!s.controls.pair && !s.chats && !s.messages;
  });
}

for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  const relay = await pwaFixture();
  let browser;
  try {
    browser = await launch(engine);
    const context = await browser.newContext({
      ...phone,
      colorScheme: 'dark',
      reducedMotion: 'reduce',
    });
    const page = await context.newPage();
    const errors = [];
    await context.route(
      (url) => url.origin !== relay.origin,
      (route) => {
        errors.push('Unexpected external request');
        return route.abort();
      },
    );
    page.on('pageerror', (e) => errors.push(e.name));
    const host = testDevice(relay, installation.id);
    await host.call('v1/state', { revision: 0, workspace: { fleet, conversations } }, 'PUT');
    await check(page, relay, host, engine.name(), errors);
    assert.deepEqual(errors, []);
    console.log(engine.name(), 'offline computer, account sign-in and heartbeat expiry passed');
  } finally {
    await browser?.close();
    await relay.close();
  }
}
