// The chat can finish following one frame before its last row is measured.
// Wait for the actual control to stop moving, then send one user gesture.
export async function placed(until, key, ready = () => true) {
  let bounds, since;
  await until(
    (s) => {
      const current = s.controls[key];
      if (!current || !ready(s) || s.reader?.glide) {
        bounds = undefined;
        return false;
      }
      if (!bounds || current.some((v, i) => Math.abs(bounds[i] - v) > 0.5)) {
        bounds = current;
        since = Date.now();
        return false;
      }
      const [x, y, width, height] = current;
      const [left, top, w, h] = s.reader.bounds;
      return (
        width > 0 &&
        height > 0 &&
        x + width / 2 > left &&
        x + width / 2 < left + w &&
        y + height / 2 > top &&
        y + height / 2 < top + h &&
        Date.now() - since >= 180
      );
    },
    'Settle ' + key + ' inside the conversation',
    18000,
  );
}
