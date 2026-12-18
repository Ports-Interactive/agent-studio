// Exercise the release window on its own Windows desktop. The sample's row count
// comes from the same offline inventory as the app, independent of the checkout.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { hiddenDesktop } from '../../scripts/hidden-desktop.mjs';

const turns = JSON.parse(readFileSync(new URL('../assets/snapshot.json', import.meta.url))).length;

export async function smoke(exe) {
  const root = fileURLToPath(new URL('../../artifacts/gpui/', import.meta.url));
  mkdirSync(root, { recursive: true });
  const out = mkdtempSync(join(root, 'smoke-'));
  const log = join(out, 'panic.txt');
  const desk = hiddenDesktop({
    ...process.env,
    STUDIO_QA_SCROLL: '1',
    STUDIO_GPUI_DEMO: '1',
    STUDIO_PREVIEW_LOG: log,
    TEMP: out,
    TMP: out,
  });
  let pid, handle, frame;
  async function until(name, ready) {
    const deadline = Date.now() + 30000;
    do {
      if (existsSync(log)) throw new Error(readFileSync(log, 'utf8'));
      const windows = await desk.windows(pid);
      const window = windows.find((w) => w.visible && w.title.startsWith('offset='));
      if (window) {
        handle = window.window;
        const info = Object.fromEntries(window.title.split(' ').map((entry) => entry.split('=')));
        frame = {
          window,
          offset: Number(info.offset),
          max: Number(info.max),
          tail: info.tail === 'true',
          items: Number(info.items),
          scale: Number(info.scale),
          width: Number(info.width),
          height: Number(info.height),
        };
        if (ready(frame)) {
          console.log(name, window.title);
          return frame;
        }
      }
      await pause(100);
    } while (Date.now() < deadline);
    throw new Error(`Timed out waiting for ${name}. Last frame: ${frame?.window.title}`);
  }
  async function size(width, height) {
    const { scale, window } = frame;
    // Keep the native frame around the client area at the display's actual DPI.
    const outerWidth = Math.round(window.width + (width - frame.width) * scale);
    const outerHeight = Math.round(window.height + (height - frame.height) * scale);
    assert(await desk.place(handle, 0, 0, outerWidth, outerHeight));
    return until('Resize', (f) => Math.abs(f.width - width) < 1 && Math.abs(f.height - height) < 1);
  }
  async function click(x, y) {
    const { window, scale, width } = frame;
    const border = (window.width - width * scale) / 2;
    const target = await desk.click(
      Math.round(window.x + border + x * scale),
      Math.round(window.y + y * scale),
    );
    assert.equal(target.window, handle, 'Click missed the preview window');
  }

  try {
    pid = await desk.start(exe, out);
    await until('Open', (f) => f.items === 1 && f.scale > 0);
    await desk.activate(handle);
    await size(1200, 760);
    await click(120, 460); // Long chat
    const atEnd = (f) => f.items === turns && f.tail && f.max > 0 && f.offset === f.max;
    const end = await until('Long chat', atEnd);
    await click(end.width - 108, 68); // First message
    const start = await until(
      'First message',
      (f) => f.items === turns && !f.tail && f.offset === 0,
    );
    assert.equal(start.max, end.max, 'Scroll range changed on reaching the first turn');
    await click((start.width + 236) / 2, start.height - 222); // Jump to end
    const back = await until('Jump to end', atEnd);
    assert.equal(back.max, end.max, 'Scroll range changed on returning to the latest turn');
    await size(900, 760);
    await until('Narrow layout', (f) => atEnd(f) && f.max > end.max);
    await size(1200, 760);
    await until('Restored layout', (f) => atEnd(f) && f.max === end.max);
    console.log('GPUI window smoke passed');
  } catch (error) {
    if (handle) await desk.picture(handle, join(out, 'failure.png')).catch(() => {});
    console.error('GPUI diagnostics', out);
    throw error;
  } finally {
    try {
      if (frame) await click(frame.width - 21, 22).catch(() => {});
      await pause(400);
      if (pid && (await desk.windows(pid)).some((w) => w.window === handle)) process.kill(pid);
    } finally {
      desk.close();
    }
  }
  if (existsSync(log)) throw new Error(readFileSync(log, 'utf8'));
}
