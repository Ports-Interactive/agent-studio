// Real GPUI controls on a private 1.x loopback relay. The test page has
// synthetic permissions. Never write to the system clipboard.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as pause } from 'node:timers/promises';
import { chromium, webkit } from 'playwright';
import { launch, phone } from './phone.mjs';
import { pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';

const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, 'blocked-'));
console.log(dir);
const code = 'let city = "São Paulo";';
async function run(engine) {
  const name = engine.name();
  const relay = await pwaFixture();
  const browser = await launch(engine);
  try {
    const { call } = testDevice(relay);
    const stamp = new Date().toISOString();
    const id = randomUUID();
    await call('v1/state/patch', {
      revision: 0,
      upsert: [
        {
          id,
          title: 'Immediate rejection fixture',
          createdAt: stamp,
          updatedAt: stamp,
          settings: { provider: 'codex', model: 'fixture', reasoning: 'medium', instructions: '' },
          messages: [
            {
              id: randomUUID(),
              role: 'assistant',
              status: 'complete',
              createdAt: stamp,
              blocks: [{ type: 'markdown', text: ['```rust', code, '```'].join('\n') }],
            },
          ],
        },
      ],
    });
    const context = await browser.newContext({ ...phone, reducedMotion: 'reduce' });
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
    await page.addInitScript(() => {
      if (window.top !== window) return;
      const clipboard = {
        writes: [],
        async writeText(text) {
          this.writes.push(text);
          if (this.writes.length === 1)
            throw new DOMException('Synthetic denial', 'NotAllowedError');
        },
      };
      Object.defineProperty(navigator, 'clipboard', { value: clipboard });
    });
    const state = () => page.evaluate(() => window.studioFrame);
    const until = async (check, label) => {
      for (const end = Date.now() + 30000; Date.now() < end;) {
        const s = await state();
        if (s && check(s)) return s;
        await pause(70);
      }
      throw Error(label);
    };
    const shot = (phase) =>
      page.screenshot({ path: join(dir, name + '-' + phase + '.png'), scale: 'css' });
    const tap = async (key) => {
      const { controls } = await until((s) => s.controls?.[key], 'Show ' + key);
      const [x, y, w, h] = controls[key];
      assert(w > 0 && h > 0 && x >= 0 && y >= 0);
      await page.touchscreen.tap(x + w / 2, y + h / 2);
    };
    await page.goto(relay.origin + '/?qa=1');
    assert(await page.evaluate(() => Array.isArray(navigator.clipboard?.writes)));
    const login = await until((s) => s.relay === 'Disconnected' && s.controls?.pair, 'Sign in');
    const [x, y, w] = login.controls.pair;
    await page.touchscreen.tap(x + w / 2, y - 29);
    await page.keyboard.insertText(relay.key);
    await pause(140);
    await tap('pair');
    const ready = await until(
      (s) => s.ready && s.chats === 1 && s.relay === 'Connected',
      'Verify workspace',
    );
    if (ready.messages !== 1) {
      if (!ready.drawer) await tap('open-nav');
      await tap('open-' + id);
    }
    const chat = await until(
      // Hydration removes a status line above the code. Wait for its final position.
      (s) => !s.drawer && !s.loadingChat && s.messages === 1 && s.controls['copy-code'],
      'Code action',
    );
    const buttonWidth = (s) => s.controls['copy-code']?.[2];
    assert(!chat.controls['run-code']);
    await tap('copy-code');
    await page.waitForFunction(() => navigator.clipboard.writes.length === 1);
    await until((s) => buttonWidth(s) > buttonWidth(chat), 'Visible failed-copy state');
    await pause(130);
    await shot('denied');
    await tap('copy-code');
    await page.waitForFunction(() => navigator.clipboard.writes.length === 2);
    await pause(160);
    await shot('retried');
    assert.deepEqual(await page.evaluate(() => navigator.clipboard.writes), [code, code]);
    assert(!relay.counts.get('POST /v1/jobs'));
    assert.deepEqual(errors, []);
    console.log(name, 'immediate clipboard rejection and Unicode retry passed');
    const attach = async () => {
      const frame = await until(
        (s) => !s.warning && (s.controls['attach-image'] || s.controls.expand),
        'Attachment controls',
      );
      if (frame.controls.expand) await tap('expand');
      await tap('attach-image');
    };
    // A browser or embedded context can refuse the picker even on a tap.
    // Intercept only file controls and never open a native chooser.
    await page.evaluate(async () => {
      const icon = await fetch('/icon-192.png');
      if (!icon.ok) throw Error('Missing synthetic image');
      const file = new File([await icon.blob()], 'fixture.png', { type: 'image/png' });
      const click = HTMLInputElement.prototype.click;
      window.fileClicks = 0;
      HTMLInputElement.prototype.click = function () {
        if (this.type !== 'file') return click.call(this);
        window.fileClicks++;
        if (window.fileClicks === 1)
          throw new DOMException('Synthetic picker denial', 'NotAllowedError');
        if (window.fileClicks === 2) return this.dispatchEvent(new Event('cancel'));
        const files = new DataTransfer();
        files.items.add(file);
        this.files = files.files;
        this.dispatchEvent(new Event('change'));
      };
    });
    await attach();
    const blocked = await until((s) => s.warning && s.controls['close-warning'], 'Picker failure');
    assert(!blocked.attachments && !blocked.uploads);
    await shot('picker-denied');
    await tap('close-warning');
    await until((s) => !s.warning, 'Dismiss message');
    await attach();
    await page.waitForFunction(() => window.fileClicks === 2);
    await pause(180);
    const canceled = await state();
    assert(!canceled.attachments && !canceled.warning);
    await attach();
    await until((s) => s.attachments === 1 && !s.uploads && !s.warning, 'Retry image picker');
    await shot('picker-retried');
    assert.equal(await page.evaluate(() => window.fileClicks), 3);
    await tap('remove-0');
    await until((s) => !s.attachments && !s.warning, 'Remove selected image');
    assert(!relay.counts.get('POST /v1/jobs'));
    assert.deepEqual(errors, []);
    console.log(name, 'image selection rejection, cancel and retry passed');
  } finally {
    await browser.close();
    await relay.close();
  }
}
for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  await run(engine);
}
