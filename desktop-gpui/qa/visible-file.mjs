// A genuine inline preview can place the action outside the conversation.
// Reach that action with user scrolling, including in a single tall answer.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { placed } from './position.mjs';
import { scroller } from './scroll.mjs';

// One.png is a 1 x 1 opaque white PNG. A bilinear atlas bleed used to
// darken its lower and right halves on D3D and WebGPU alike.
export function checkTinyImage(png, s, id, scale = 1) {
  const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');
  const { width, data } = PNG.sync.read(png);
  const [x, y, w, h] = s.controls[id];
  const left = (width - s.width * scale) / 2 + x * scale;
  const [, top, , height] = s.reader.bounds;
  assert(w >= 63 && h >= 63);
  let count = 0;
  for (const dx of [0.2, 0.5, 0.8])
    for (const dy of [0.2, 0.5, 0.8]) {
      const row = y + h * dy;
      if (row < top + 2 || row >= top + height - 2) continue;
      const p = 4 * (Math.floor(row * scale) * width + Math.floor(left + dx * w * scale));
      assert(
        Math.min(...data.subarray(p, p + 3)) >= 250,
        'Expected a solid pixel at ' + dx + ', ' + dy,
      );
      count++;
    }
  assert(count >= 3, 'Expected the tiny picture to be in view');
}

// Cards include the owning reply id. The navigation badge, empty state,
// library rows, jobs and editor buttons can all share the same prefix.
export const screenCard = /^screen-[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}-.+/i;

export async function reachFile(driver, target) {
  const { until, page, input } = driver;
  const find = (s) =>
    Object.keys(s.controls).find((k) =>
      typeof target === 'string' ? target === k : target.test(k),
    );
  const settled = (s) => s.reader.bounds[3] > 0 && !s.reader.glide && !s.running;
  const start = Date.now();
  const read = async () => until((s) => settled(s) && find(s), 'Layout ' + target, 20000);
  const id = find(await read());
  const preview = /^open-files-.*-(?:sample-[12]|trail-[012])$/.test(id);
  const image = /^open-files-.*-sample-0$/.test(id);
  for (;;) {
    const frame = await read();
    const [, top, , span] = frame.reader.bounds;
    const [, y, , h] = frame.controls[id];
    const center = y + h / 2;
    assert(
      Date.now() - start < 30000,
      'Place ' + id + ' at ' + center + ' inside ' + top + '..' + (top + span),
    );
    if (center >= top + 5 && center <= top + span - 5) {
      const enough = (s) => {
        const source = preview ? s.viewer.previews : image ? s.viewer.pictures : null;
        return (
          !source ||
          (source.tiles.includes(id) && source.loaded === source.visible && source.errors === 0)
        );
      };
      // A small card can get taller as its opening rows arrive.
      if (!enough(frame)) {
        await until(
          (s) => enough(s) || !s.controls[id] || s.controls[id][1] !== y,
          'Resolve ' + id,
          25000,
        );
        continue;
      }
      await placed(until, id, enough);
      return id;
    }
    await scroller(
      { page, input, state: async () => {
        // Use a clear patch of the reading surface when a native player or a
        // sandbox covers its centre. Interactive frames get their own tests.
        const {reader, viewer} = await read();
        const [x, y, width, height] = reader.bounds;
        const clear = viewer.cards?.length ? Math.min(...viewer.cards.map(c=>c.bounds[0]-x)) : width;
        return { controls: { chat: [x, y, Math.max(1,clear), height] } };
      } },
      'chat',
    )(center - top - span / 2);
  }
}
