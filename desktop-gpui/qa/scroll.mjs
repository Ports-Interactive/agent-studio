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
          // Chromium otherwise divides offsetX/Y by the device scale.
          // GPUI uses these offsets, so on a retina viewport an unbound
          // synthetic swipe can scroll a completely different control.
          const move = (type, offset) => {
            const pointer = new PointerEvent(type, {
              view: window,
              bubbles: true,
              cancelable: true,
              pointerId: 91,
              pointerType: 'touch',
              isPrimary: true,
              clientX: horizontal ? origin - offset : x,
              clientY: horizontal ? y : origin - offset,
              buttons: type === 'pointerup' ? 0 : 1,
            });
            if (type === 'pointerdown' && target instanceof HTMLCanvasElement) {
              const box = target.getBoundingClientRect();
              let hit;
              target.addEventListener(
                'pointerdown',
                (event) => {
                  hit = [event.offsetX, event.offsetY];
                },
                { capture: true, once: true },
              );
              target.dispatchEvent(pointer);
              if (
                !hit ||
                Math.abs(hit[0] + box.x - pointer.clientX) > 1 ||
                Math.abs(hit[1] + box.y - pointer.clientY) > 1
              ) {
                throw Error('Synthetic swipe missed its GPUI canvas coordinates');
              }
            } else target.dispatchEvent(pointer);
          };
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
