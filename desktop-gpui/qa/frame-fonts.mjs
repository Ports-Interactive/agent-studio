// Run after the paired viewer has signed in to the isolated relay fixture.
// Reuse its synthetic visual and screen. This test never reads device fonts.
import assert from 'node:assert/strict';
import { screenCard } from './visible-file.mjs';
import { expect } from '@playwright/test';

export async function frameFonts({ page, screen, until, button, type }) {
  const outer = () => page.frameLocator('[data-studio-surface]:visible > iframe');
  const inner = () => outer().frameLocator('iframe');
  const local = 'agent-studio.appearance';
  assert(new URL(page.url()).hostname === '127.0.0.1');
  const before = await page.evaluate((name) => localStorage.getItem(name), local);
  const missing = [];
  const network = (request) => {
    if (request.resourceType() === 'font' && !request.url().startsWith('data:')) {
      missing.push(new URL(request.url()).protocol);
    }
  };

  const graphics = [];
  const onConsole = (entry) => {
    // Keep only the category. Do not log arbitrary console data.
    if (/GPU error during frame|Queue::write_texture|Validation Error/.test(entry.text())) {
      graphics.push('GPU upload error');
    }
  };

  const promptPixels = async () => {
    const { controls } = await until((s) => s.controls['reading-bubble-0'], 'Rendered prompt');
    const [x, y, w, h] = controls['reading-bubble-0'];
    const screenshot = await page.screenshot({
      scale: 'css',
      clip: {
        x: Math.round(x + 8),
        y: Math.round(y + 6),
        width: Math.round(w - 16),
        height: Math.round(h - 12),
      },
    });
    const pixels = await page.evaluate(async (png) => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + png;
      await image.decode();
      const c = document.createElement('canvas');
      c.width = image.width;
      c.height = image.height;
      const ctx = c.getContext('2d');
      ctx.drawImage(image, 0, 0);
      const { data } = ctx.getImageData(0, 0, c.width, c.height);
      let foreground = 0,
        color = 0;
      const columns = new Set();
      for (let i = 0; i < data.length; i += 4) {
        const x = (i / 4) % c.width;
        const [r, g, b] = data.subarray(i, i + 3);
        if (x < c.width - 27 && Math.min(r, g, b) > 120) {
          foreground++;
          columns.add(x);
        }
        if (x > c.width - 30 && Math.max(r, g, b) - Math.min(r, g, b) > 55) color++;
      }
      return { foreground, color, width: columns.size };
    }, screenshot.toString('base64'));
    console.log('Prompt foreground, colored emoji and occupied columns', pixels);
    assert(
      pixels.foreground > 100 && pixels.width > 40,
      'Prompt letters are visible on the GPUI canvas',
    );
    assert(pixels.color > 12, 'The ending emoji uses the color atlas');
  };

  const setFonts = async (fonts) => {
    await page.evaluate(
      ([key, fonts]) => {
        localStorage.setItem(key, JSON.stringify({ version: 1, fonts, ligatures: false }));
      },
      [local, fonts],
    );
    await page.reload();
    await until(
      (s) => s.ready && s.appearance?.fonts.every((f) => f.changed && f.ready && f.resolved),
      'Resolve all three bundled choices after app launch',
      30000,
    );
  };

  const send = async (kind) => {
    // Reload may reopen an empty scratch before any computer is assigned.
    // Use the same + action as the initial pairing journey in that case.
    const initial = await until(
      (s) => s.ready && s.available === 4 && s.composition?.projectsReady,
      'Restore the paired fleet and local projects',
    );
    const fresh = initial.composition.scratch && !initial.composition.placed;
    if (initial.messages || initial.draft || fresh) await button('mobile-new');
    await until(
      (s) =>
        !s.messages && !s.draft && !s.viewer.visible &&
        s.composition.placed && s.auth === 'ready' && s.models > 0,
      'Empty phone composer on the paired computer',
    );
    await type(kind === 'visual' ? '[visual] Read 123 😀' : '[screen]');
    await until((s) => s.composition.send, 'Enable sending to the selected account');
    await button('submit');
    await until(
      (s) => s.messages === 2 && !s.saving && s.outcome === 'complete',
      kind + ' from the isolated provider',
      45000,
    );
    if (kind === 'screen') {
      const find = (s) => Object.keys(s.controls).find((id) => screenCard.test(id));
      await button(find(await until(find, 'Saved screen')));
    }
    const f = await until((s) => s.viewer?.loaded || s.viewer?.errors, 'Mounted ' + kind, 25000);
    assert.equal(f.viewer.errors, 0);
    await expect(page.locator('[data-studio-surface]:visible > iframe')).toHaveAttribute(
      'sandbox',
      'allow-scripts',
    );
    await expect(outer().locator('iframe')).toHaveAttribute('sandbox', 'allow-scripts');
    await expect(
      inner().getByRole('button', {
        name: kind === 'screen' ? 'Read count' : 'Next color',
      }),
    ).toBeVisible();
  };

  const verify = async (body, code, absent) => {
    const actual = await inner()
      .locator('body')
      .evaluate(
        async (el, [text, mono, other]) => {
          const normalize = (s) => s.replaceAll('"', '').replaceAll("'", '').trim();
          const family = (el) => normalize(getComputedStyle(el).fontFamily.split(',')[0]);
          const code = document.createElement('code');
          code.hidden = true;
          el.appendChild(code);
          const rendered = [family(el), family(code)];
          const ligatures = getComputedStyle(code).fontVariantLigatures;
          code.remove();
          // check() alone can succeed on an unregistered local fallback. Demand
          // a real loaded @font-face, its expected family and a bundled data URL.
          const rules = Array.from(document.styleSheets).flatMap((s) =>
            Array.from(s.cssRules).filter((r) => r.type === CSSRule.FONT_FACE_RULE),
          );
          const files = rules.filter((r) =>
            [text, mono].includes(normalize(r.style.getPropertyValue('font-family'))),
          );
          const embedded = files.every((r) =>
            /data:font\/(?:ttf|otf);base64,/.test(r.style.getPropertyValue('src')),
          );
          const loaded = [];
          for (const font of [text, mono]) {
            for (const weight of ['400', '700']) {
              const faces = await document.fonts.load(
                weight + ' 16px ' + JSON.stringify(font),
                'Porto',
              );
              loaded.push(faces.some((f) => f.status === 'loaded' && normalize(f.family) === font));
            }
          }
          const leaked = rules.some(
            (r) => normalize(r.style.getPropertyValue('font-family')) === other,
          );
          return { rendered, ligatures, embedded, loaded, leaked, faces: files.length };
        },
        [body, code, absent],
      );
    assert.deepEqual(actual.rendered, [body, code]);
    assert.equal(actual.ligatures, 'none');
    assert(actual.faces >= 2 && actual.embedded);
    assert.deepEqual(actual.loaded, [true, true, true, true]);
    assert(!actual.leaked, 'No unrelated family travels with the visible document');
  };

  page.on('request', network);
  page.on('console', onConsole);
  try {
    for (const [ui, chat, code] of [
      ['Inter Variable', 'Source Serif 4 Variable', 'JetBrains Mono Variable'],
      ['Atkinson Hyperlegible Next Variable', 'OpenDyslexic', 'Fira Code Variable'],
    ]) {
      const variant = code.split(' ')[0].toLowerCase();
      await setFonts({ interface: ui, chat, code });
      await send('visual');
      await verify(chat, code, ui);
      await inner().getByRole('button', { name: 'Next color' }).tap();
      await expect(inner().locator('p')).toHaveText('Lime');
      await screen('visual-fonts-' + variant);
      await promptPixels();
      await send('screen');
      await verify(ui, code, chat);
      await inner().getByRole('button', { name: 'Read count' }).tap();
      await expect(inner().locator('output')).toHaveText('3', { timeout: 25000 });
      await screen('screen-fonts-' + variant);
      await button('document-close');
      await until((s) => !s.viewer.modal && !s.viewer.visible, 'Dismiss screen');
    }
    assert.deepEqual(missing, [], 'No external font requests');
    assert.deepEqual(graphics, [], 'Every glyph uploaded to the expected atlas');
    console.log('Both sandboxes loaded the selected font families and retained interaction');
  } finally {
    page.off('request', network);
    page.off('console', onConsole);
    await page.evaluate(
      ([name, value]) => {
        if (value == null) localStorage.removeItem(name);
        else localStorage.setItem(name, value);
      },
      [local, before],
    );
    await page.reload();
    await until((s) => s.ready, 'Restore isolated viewer preferences');
  }
}
