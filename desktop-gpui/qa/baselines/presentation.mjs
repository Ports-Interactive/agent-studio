// Common observer for both production pages. No knowledge of WASM exports,
// store objects, framework internals, worker messages or local storage.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { measure } from './sample.mjs';
import { changedFeed } from './paint.mjs';

export function onDocument(instrument) {
  if (window.top !== window) return;
  const data = (window.pairedJourney = { keys: [], frames: [] });
  const subsequent = (done) =>
    requestAnimationFrame(() => requestAnimationFrame(() => done(performance.now())));
  if (instrument) {
    const boot = () => {
      const field = document.querySelector('[aria-label="Message"]')
        ? 'warm'
        : document.querySelector('#workspace-key, [aria-label="Workspace key"]')
          ? 'login'
          : null;
      if (!field || data[field]) requestAnimationFrame(boot);
      else
        subsequent((at) => {
          data[field] = at;
          if (field === 'login') requestAnimationFrame(boot);
        });
    };
    requestAnimationFrame(boot);
  }
  // Assert the same input count during calibration. The timed series also
  // measures input dispatch to the next two frame callbacks.
  addEventListener(
    'input',
    () => {
      if (!data.typing) return;
      if (!instrument) {
        data.keys.push(true);
        return;
      }
      const begin = performance.now();
      subsequent((at) => data.keys.push(at - begin));
    },
    { capture: true, passive: true },
  );
  data.row = (gpui, uuid, number) => {
    data.done = false;
    addEventListener(
      'touchend',
      () => {
        const start = instrument ? performance.now() : 0;
        const match = () => {
          const found = gpui
            ? document
                .querySelector('[role="log"]')
                ?.textContent.replace(/\s+/g, '')
                .includes('returnvalue+' + number + ';')
            : document.querySelector('[data-message-id="' + uuid + '"]');
          if (!found) {
            requestAnimationFrame(match);
            return;
          }
          subsequent((at) => {
            if (instrument) data.switchMs = at - start;
            data.done = true;
          });
        };
        requestAnimationFrame(match);
      },
      { once: true, passive: true, capture: true },
    );
  };
  data.begin = () => {
    if (!instrument) return;
    const collect = () => {
      data.frames.push(performance.now());
      data.frame = requestAnimationFrame(collect);
    };
    requestAnimationFrame(collect);
  };
}

export async function navigation(page, name) {
  if (!measure) return;
  await page.waitForFunction((name) => window.pairedJourney?.[name] > 0, name);
  return page.evaluate((name) => {
    const nav = performance.getEntriesByType('navigation')[0];
    const assets = [nav, ...performance.getEntriesByType('resource')].filter(
      (r) =>
        r.name.startsWith(location.origin + '/') && !new URL(r.name).pathname.startsWith('/v1/'),
    );
    const bytes = (field) => assets.reduce((sum, r) => sum + (r[field] || 0), 0);
    return {
      readyMs: window.pairedJourney[name],
      responseMs: nav.responseEnd,
      dclMs: nav.domContentLoadedEventEnd,
      servedByWorker: !!nav.workerStart,
      requests: assets.length,
      transferred: bytes('transferSize'),
      encoded: bytes('encodedBodySize'),
      decoded: bytes('decodedBodySize'),
    };
  }, name);
}

export async function choose(page, gpui, chat, tap) {
  const last = chat.messages.at(-1);
  const number = last.blocks.at(-1).text.match(/return value \+ (\d+);/)[1];
  await page.evaluate((args) => window.pairedJourney.row(...args), [gpui, last.id, number]);
  await tap();
  await page.waitForFunction(() => window.pairedJourney.done);
  if (measure) return page.evaluate(() => window.pairedJourney.switchMs);
}

export async function type(page, text) {
  await page.evaluate(() => {
    window.pairedJourney.typing = true;
  });
  for (const ch of text) {
    await page.keyboard.insertText(ch);
    await pause(48);
  }
  await page.waitForFunction((n) => window.pairedJourney.keys.length >= n, text.length);
  const samples = await page.evaluate(() => {
    window.pairedJourney.typing = false;
    return window.pairedJourney.keys;
  });
  assert.equal(samples.length, text.length, 'Expected one input per character');
  if (measure) return samples;
}

// Chromium offers real mobile touch dispatch. Playwright mobile WebKit has
// no swipe protocol, so no WebKit swipe timings are inferred from a tap.
export async function swipe(page, cdp, shot) {
  const touch = (type, y) =>
    cdp.send('Input.dispatchTouchEvent', { type, touchPoints: y ? [{ x: 184, y }] : [] });
  const first = await shot('before-scroll');
  await page.evaluate(() => window.pairedJourney.begin());
  await touch('touchStart', 192);
  for (let y = 204; y <= 564; y += 12) {
    await touch('touchMove', y);
    await pause(12);
  }
  // End with a controlled stop. Lifting while the finger is moving can
  // start a fling and swallow the next tap even on stationary content.
  // Keep the original 225 ms observation after the last move on both PWAs.
  await pause(180);
  await touch('touchEnd');
  await pause(45);
  const frames = await page.evaluate(() => {
    const probe = window.pairedJourney;
    if (probe.frame) cancelAnimationFrame(probe.frame);
    return probe.frames.slice(1).map((t, i) => t - probe.frames[i]);
  });
  const last = await shot('scrolled');
  const changed = changedFeed(first, last);
  assert(changed > 2000, 'No visible scroll in the message feed (' + changed + ')');
  if (measure) {
    assert(frames.length > 2);
    return { frames, changed };
  }
}
