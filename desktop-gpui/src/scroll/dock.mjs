// Validate geometry in GPUI logical pixels independently of native DPI.
// Tests use a fixture window isolated by qa/window-input.ps1.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

// Probe markers measure the content box inside each card's one-pixel
// border. Compare the outer boxes to a grip on the parent window instead.
// GPUI snaps borders to whole physical pixels, e.g. 2/3 px at 150% DPI.
function dockWidth(frame) {
  const panel = frame.controls['docked-panel'],
    gap = frame.controls['resize-document'];
  if (!panel || !gap) return;
  return panel[2] + 2 * (panel[1] - gap[1]);
}

export function checkCards(frame) {
  const { controls: c } = frame;
  const title = c['window-title'],
    chat = c['chat-card'],
    gap = c['resize-document'],
    panel = c['docked-panel'];
  assert(title && chat && gap && panel, 'Title, chat and panel must have distinct regions');
  const border = panel[1] - gap[1];
  assert(
    border > 0 &&
      border <= 1.01 &&
      Math.abs(border * frame.scale - Math.round(border * frame.scale)) < 0.01,
    'Cards have a pixel-aligned border',
  );
  assert(
    Math.abs(title[1]) < 0.01 && Math.abs(title[1] + title[3] - gap[1]) < 0.01,
    'Title stays outside the card',
  );
  assert(
    Math.abs(chat[1] - panel[1]) < 0.01 && Math.abs(chat[3] - panel[3]) < 0.01,
    'Sibling cards',
  );
  assert(
    Math.abs(chat[0] + chat[2] + border - gap[0]) < 0.01 &&
      Math.abs(gap[0] + gap[2] + border - panel[0]) < 0.01,
    'Gap exactly between cards',
  );
  assert(
    Math.abs(gap[2] - 12) <= 1 && Math.abs(gap[3] - panel[3] - 2 * border) < 0.01,
    'Full height grip in 12 px gutter',
  );
  assert(chat[2] + 2 * border >= 419 && dockWidth(frame) >= 359, 'Room for both cards');
  return { panel, gap };
}
// Measure contrast on the rendered pixels, including the neighboring card
// shadows and the DPI scaling of the isolated Windows desktop.
function checkFocus(frame, image, focused) {
  const [x, y, w, h] = frame.controls['resize-document'];
  const scale = frame.scale;
  const center = (x + w / 2) * scale + (image.width - frame.width * scale) / 2;
  const light = (col, row) => {
    const start = (Math.round(row) * image.width + Math.round(col)) * 4;
    const rgb = image.data.subarray(start, start + 3);
    const linear = (value) => {
      const v = value / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    };
    return 0.05 + 0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2]);
  };
  let weakest = Infinity;
  for (const t of [0.2, 0.5, 0.8]) {
    const row = (y + h * t) * scale;
    const background = light(center - 4 * scale, row);
    const ratios = [-1, 0, 1].map((dx) => {
      const ink = light(center + dx, row);
      return Math.max(ink / background, background / ink);
    });
    const ratio = Math.max(...ratios);
    weakest = Math.min(weakest, ratio);
    assert(focused ? ratio >= 3 : ratio < 1.25, 'Unexpected rendered splitter contrast ' + ratio);
  }
  return weakest;
}

export async function resizeCards({ state, input, until, shot, image }) {
  const first = checkCards(state());
  input('home');
  await until((s) => Math.abs(dockWidth(s) - 360) < 1, 'Home narrows to minimum');
  input('shiftleft');
  await until((s) => Math.abs(dockWidth(s) - 410) < 1, 'Shift Left expands by 50 px');
  input('shiftright');
  await until((s) => Math.abs(dockWidth(s) - 360) < 1, 'Shift Right contracts by 50 px');
  input('end');
  await until(
    (s) => s.controls['docked-panel']?.[2] > first.panel[2] + 5,
    'End leaves the chat reserve',
  );
  input('enter');
  await until(
    (s) => !s.viewer.width && s.controls['docked-panel']?.[2] < first.panel[2] - 5,
    'Enter clears device preference',
  );
  const before = checkCards(state());
  const focused = (s) => s.controls['resize-document-focus'];
  await until(focused, 'Keyboard reveals a focus bar');
  const [fx, , fw] = focused(state());
  const [gx, , gw] = before.gap;
  assert(
    fw >= 1.9 && fw <= 3 && Math.abs(fx + fw / 2 - gx - gw / 2) < 1,
    'Focus bar centered in the grip',
  );
  await shot('artifact-focus');
  checkFocus(state(), image('artifact-beside'), false);
  const ratio = checkFocus(state(), image('artifact-focus'), true);
  console.log('Visible splitter contrast', ratio.toFixed(1));
  input('tab');
  await until((s) => !focused(s), 'Tab reaches the next document action');
  input('backtab');
  await until(focused, 'Shift Tab returns to the splitter');
  await pause(520);
  const [x, y, w, h] = before.gap;
  input('dragx', x + w / 2, y + h / 2, Math.round(-46 * state().scale));
  await until(
    (s) => !s.drag && s.viewer.width && s.controls['docked-panel']?.[2] > before.panel[2] + 40,
    'Expand the dock with the mouse',
  );
  const after = checkCards(state());
  assert(
    Math.abs(after.panel[2] - before.panel[2] - 46) < 2,
    'Pointer matches DPI-aware grip movement',
  );
  await shot('artifact-resized');
  const [left, top, width, height] = after.gap;
  const gripX = left + width / 2,
    gripY = top + height / 2;
  const saved = state().viewer.width;
  await pause(600);
  try {
    input('dragxhold', gripX, gripY, Math.round(32 * state().scale));
    await until((s) => s.drag === 2 && s.viewer.width < saved - 30, 'Provisional resize');
    input('escape');
    await until(
      (s) => !s.drag && s.viewer.width === saved && s.viewer.docked,
      'Escape during drag restores the prior width and keeps the viewer open',
    );
  } finally {
    input('release', gripX + 32, gripY);
  }
}
