// Imported by workspace-native.mjs --paired, after signing a private desktop into
// the same disposable relay. Actions use the real GPUI hit regions and keyboard.
import { chromium, webkit } from 'playwright';
import { launch, phone } from './phone.mjs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import assert from 'node:assert/strict';

export async function exerciseViewer(desktop) {
  const { relay, out } = desktop;
  for (const engine of [chromium, webkit]) {
    const name = engine.name();
    if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== name) continue;
    const browser = await launch(engine);
    const ctx = await browser.newContext(phone);
    const page = await ctx.newPage();
    const errors = [];
    const scrub = (s) =>
      String(s)
        .replaceAll(relay.key, '[fixture]')
        .replace(/[a-f0-9]{48,}/gi, '[redacted]');
    page.on('pageerror', (e) => {
      const message = scrub(e.stack || e.message || e);
      console.log('Page exception', e.name, JSON.stringify(message));
      errors.push(message);
    });
    page.on('console', (m) => {
      if (m.type() === 'error') console.log('Page console', scrub(m.text()));
    });
    const state = () => page.evaluate(() => window.studioFrame);
    const screen = async (stage) => {
      await page.waitForTimeout(280);
      const path = join(out, name + '-' + stage + '.png');
      await page.screenshot({ path, scale: 'css' });
      console.log(name, stage);
    };
    const until = async (predicate, what, ms = 18000) => {
      const start = Date.now();
      while (Date.now() - start < ms) {
        const frame = await state();
        if (frame && predicate(frame)) return frame;
        if (errors.length) throw Error(what + ' ' + errors.join('\n'));
        await pause(75);
      }
      throw Error(what);
    };
    const button = async (key) => {
      const frame = await until((s) => s.controls?.[key], 'Locate ' + key, 8000);
      const [x, y, w, h] = frame.controls[key];
      assert(w > 0 && h > 0);
      await page.touchscreen.tap(x + w / 2, y + h / 2);
    };
    const login = async (key) => {
      const frame = await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls?.pair,
        'Login page',
      );
      assert(!frame.controls.submit && !frame.controls['open-nav']);
      const [x, y, w] = frame.controls.pair;
      await page.touchscreen.tap(x + w / 2, y - 29);
      await page.keyboard.insertText(key);
      await pause(150);
      await button('pair');
    };
    const type = async (text) => {
      let frame = await state();
      if (frame.controls.expand) {
        await button('expand');
        frame = await until((s) => !s.controls.expand, 'Expand composer');
      }
      const [, y] = frame.controls.submit;
      await page.touchscreen.tap(105, y - 29);
      await page.keyboard.insertText(text);
      await until(
        (s) => s.draft === new TextEncoder().encode(text).byteLength,
        'Type into composer',
        5500,
      );
    };
    try {
      await page.goto(relay.origin + '/?qa=1');
      await until(
        (s) => s.relay === 'Disconnected' && s.controls?.pair,
        'First signed-out frame',
        45000,
      );
      await screen('login');
      await button('install');
      await button('install-viewer');
      await screen('install');
      assert(!(await state()).controls['windows-installer']);
      await button('close-install');
      await button('toggle-key');
      await button('toggle-key');
      const bad = page.waitForResponse(
        (r) =>
          r.request().method() === 'POST' &&
          r.url().startsWith(relay.origin + '/v1/') &&
          [400, 401, 403].includes(r.status()),
        { timeout: 8500 },
      );
      await login('bad-fixture-input'.repeat(3));
      await bad;
      await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
        'Reject bad workspace key',
      );
      assert.equal((await state()).chats, 0);
      await login(relay.key);
      const ready = await until(
        (s) => s.ready && s.available === 4 && s.models > 0,
        'Receive fleet',
      );
      await screen('welcome');
      const prompt = 'From ' + name;
      await type(prompt);
      await button('submit');
      await until(
        (s) => !s.draft && s.messages === 2 && s.chats === ready.chats + 1,
        'Save remote prompt',
      );
      await until(
        (s) => s.messages === 2 && !s.saving && s.outcome === 'complete',
        'Complete remote turn',
        30000,
      );
      await screen('reply');
      await desktop.until(
        (s) => s.chats === ready.chats + 1 && !s.running && !s.saving,
        'Save on desktop',
      );
      const chat = desktop.saved().chats.find((c) => c.messages[0]?.blocks?.[0]?.text === prompt);
      assert.ok(chat);
      assert.equal(chat.messages[1].status, 'complete');
      assert(
        chat.messages[1].blocks.some((b) => b.type === 'markdown' && b.text === 'Codex answer'),
      );
      await desktop.press('open-' + chat.id);
      await desktop.until((s) => s.messages === 2 && s.outcome === 'complete', 'Show remote turn');
      await desktop.shot(name + '-on-desktop');
      await desktop.send('Back from desktop');
      await desktop.until(
        (s) => s.messages === 4 && !s.saving && s.outcome === 'complete',
        'Complete on desktop',
      );
      await until(
        (s) => s.messages === 4 && s.outcome === 'complete',
        'Receive completed desktop turn',
      );
      await screen('synced');
      const draft = 'Hold on ' + name;
      await type(draft);
      await desktop.until((s) => s.draft === draft.length, 'Desktop received phone draft', 18000);
      relay.offline = true;
      try {
        await page.reload();
        const blocked = await until(
          (s) => !s.ready && s.relay === 'Reconnecting',
          '503 response during session restore',
          30000,
        );
        assert.equal(blocked.chats, 0);
        assert(!blocked.controls.submit && !blocked.controls['open-nav']);
        await screen('recovering');
      } finally {
        relay.offline = false;
      }
      await until(
        (s) => s.ready && s.chats === ready.chats + 1 && s.available === 4,
        'Restore verified workspace automatically',
        35000,
      );
      if ((await state()).messages !== 4) {
        await button('open-nav');
        await button('open-' + chat.id);
      }
      await until(
        (s) => s.messages === 4 && s.draft === draft.length,
        'Hydrate selected chat and draft',
      );
      await screen('restored');
      await button('submit');
      await until(
        (s) => !s.draft && s.messages === 6 && s.outcome === 'complete',
        'Complete restored draft',
        30000,
      );
      await desktop.until(
        (s) => !s.draft && !s.saving && s.messages === 6 && s.outcome === 'complete',
        'No duplicate after reconnection',
        20000,
      );
      const peer = await ctx.newPage();
      await peer.goto(relay.origin + '/?qa=1');
      await peer.waitForFunction(() => window.studioFrame?.ready);
      await page.bringToFront();
      await button('open-nav');
      await until((s) => s.drawer, 'Phone navigation');
      await screen('drawer');
      await button('connections');
      await until((s) => s.page === 'Connections', 'Phone connections');
      await screen('connections');
      await button('relay-configure');
      await button('sign-out');
      const cleared = await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
        'Sign out',
      );
      assert.equal(cleared.chats, 0);
      assert.equal(cleared.draft, 0);
      assert.equal(cleared.messages, 0);
      assert(!cleared.controls.submit && !cleared.panel);
      await peer.bringToFront();
      await peer.waitForFunction(
        () =>
          window.studioFrame?.relay === 'Disconnected' &&
          !window.studioFrame.ready &&
          !window.studioFrame.chats &&
          !window.studioFrame.draft,
      );
      await peer.close();
      await page.bringToFront();
      await page.reload();
      await until(
        (s) => !s.ready && s.relay === 'Disconnected' && s.controls.pair,
        'Remain signed out on reload',
      );
      assert.deepEqual(errors, []);
      console.log(name, 'passed paired GPUI');
    } catch (e) {
      await screen('failure').catch(() => {});
      const last = await state().catch(() => null);
      console.log(
        'Last frame',
        JSON.stringify({ ...last, controls: Object.keys(last?.controls || {}) }),
      );
      console.log('Fixture route counts', JSON.stringify(Object.fromEntries(relay.counts)));
      throw Error(scrub(e));
    } finally {
      await browser.close();
    }
  }
}
