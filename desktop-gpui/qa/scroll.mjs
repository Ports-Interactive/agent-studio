import { setTimeout as pause } from 'node:timers/promises';

export function scroller({ state, page, input }, key, horizontal = false) {
  return async (delta) => {
    const [x, y, width, height] = (await state()).controls[key];
    const point = [x + width / 2, y + height / 2];
    if (page) {
      // WebKit's mobile target has no mouse wheel. Dispatch the pointer sequence
      // to the canvas so GPUI must resolve the gesture and scroll the list.
      await page.evaluate(
        async ({ x, y, dy, span, horizontal }) => {
          const target = document.elementFromPoint(x, y);
          const step = Math.sign(dy) * Math.min(Math.abs(dy), span * 0.7);
          const origin = (horizontal ? x : y) + step / 2;
          const move = (type, offset) =>
            target.dispatchEvent(
              new PointerEvent(type, {
                bubbles: true,
                cancelable: true,
                pointerId: 91,
                pointerType: 'touch',
                isPrimary: true,
                clientX: horizontal ? origin - offset : x,
                clientY: horizontal ? y : origin - offset,
                buttons: type === 'pointerup' ? 0 : 1,
              }),
            );
          move('pointerdown', 0);
          for (let i = 1; i <= 16; i++) {
            await new Promise(requestAnimationFrame);
            move('pointermove', step * (1 - (1 - i / 16) ** 2));
          }
          await new Promise((r) => setTimeout(r, 120));
          move('pointerup', step);
        },
        { x: point[0], y: point[1], dy: delta, span: horizontal ? width : height, horizontal },
      );
    } else
      input(
        'wheel',
        ...point,
        -120 * Math.sign(delta) * Math.max(1, Math.round(Math.abs(delta) / 63)),
      );
    await pause(370);
  };
}
