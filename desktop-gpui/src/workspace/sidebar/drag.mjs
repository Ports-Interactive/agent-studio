// A held pin crosses its sibling without opening either conversation.
// Capture the actual GPUI bounds before, during and after two cancellations.
import assert from 'node:assert/strict';

// Windows receives the same coordinates as a physical drag through the
// hidden GPUI desktop at the window's actual device scale. The release
// after cancellation is deliberately inside the original chat button.
export async function desktopReorder({ f, until, input, shot }) {
  const stable = (a, b) =>
    until(
      (s) =>
        !s.saving &&
        !s.navigation.pressed &&
        !s.navigation.landing &&
        !s.panel &&
        !s.messages &&
        s.controls[a]?.[1] < s.controls[b]?.[1],
      'Persist only the requested pin order without activating either row',
    );
  const start = await stable(f.pinB, f.pinA);
  const [left, top, width, height] = start.controls[f.pinB];
  const gap = start.controls[f.pinA][1] - top;
  const x = left + width * 0.33,
    y = top + height / 2;
  const travel = gap - 6;
  const distance = Math.round(travel * start.scale);
  for (const cancel of ['escape', 'hover']) {
    input('draghold', x, y, distance);
    try {
      const s = await until(
        (s) =>
          s.navigation.pressed &&
          s.controls['nav-lift'] &&
          Math.abs(s.controls[f.pinA]?.[1] - top) < 1.2,
        'Lift a pin in the Windows application',
      );
      assert(
        Math.abs(s.controls[f.pinB][1] - top - travel) < 1.2,
        'Pointer grab stays in place at desktop DPI',
      );
      if (cancel === 'escape') {
        await shot('groups-lift');
        input('escape');
      } else {
        input('hover', x + 6, y);
      }
      await stable(f.pinB, f.pinA);
    } finally {
      input('release', x, y);
    }
    await stable(f.pinB, f.pinA);
  }
  await shot('groups-cancelled');
  input('drag', x, y, distance);
  await stable(f.pinA, f.pinB);
  await shot('groups-pointer');
  input('drag', x, y + gap, -distance);
  await stable(f.pinB, f.pinA);
}

export async function checkReorder({ f, page, until, screen }) {
  const first = f.pinB,
    second = f.pinA;
  await page.evaluate(
    ([first, second]) => {
      let frame = window.studioFrame;
      window.lifted = [];
      Object.defineProperty(window, 'studioFrame', {
        configurable: true,
        get: () => frame,
        set(next) {
          frame = next;
          if (
            window.lifted &&
            next?.navigation &&
            next.controls?.[first] &&
            next.controls?.[second]
          ) {
            window.lifted.push({
              first: next.controls[first][1],
              second: next.controls[second][1],
              dragging: next.navigation.pressed,
              gliding: next.navigation.landing,
            });
          }
        },
      });
      window.addEventListener(
        'pointerdown',
        (e) => {
          const { pointerId, pointerType, target } = e;
          window.lostGrab = () =>
            target.dispatchEvent(
              new PointerEvent('pointercancel', {
                pointerId,
                pointerType,
                isPrimary: true,
                bubbles: true,
              }),
            );
        },
        true,
      );
    },
    [first, second],
  );
  for (const reduced of [false, true]) {
    await page.emulateMedia({ reducedMotion: reduced ? 'reduce' : 'no-preference' });
    const start = await until(
      (s) =>
        s.appearance?.reduced === reduced &&
        s.navigation.drawer.progress === 1 &&
        !s.navigation.landing &&
        s.controls[first] &&
        s.controls[second],
      'Stable pin list',
    );
    const [x, y, w, h] = start.controls[first];
    const y2 = start.controls[second][1];
    const cx = x + w * 0.36;
    await page.mouse.move(cx, y + h / 2);
    await page.mouse.down();
    try {
      await page.evaluate(() => {
        window.lifted = [];
      });
      await page.mouse.move(cx, y2 + h / 2 - 8, { steps: 4 });
      // The fourth pointermove may still be waiting to paint. With
      // motion reduced, the neighbor jumps to its destination as soon
      // as the pointer crosses halfway, before the final drag position.
      const held = await until(
        (s) =>
          s.navigation.pressed &&
          s.controls['nav-lift'] &&
          Math.abs(s.controls[second]?.[1] - y) < 1.1 &&
          Math.abs(s.controls[first]?.[1] - (y2 - 8)) < 1.1,
        'Both the lifted pin and its neighbor reach their requested positions',
      );
      assert(Math.abs(held.controls[first][1] - (y2 - 8)) < 1.1, 'The pin follows the grab point');
      await screen('groups-lift' + (reduced ? '-reduced' : ''));
      if (reduced) await page.evaluate(() => window.lostGrab());
      else await page.keyboard.press('Escape');
      const returned = await until(
        (s) =>
          s.drawer &&
          !s.navigation.pressed &&
          !s.navigation.landing &&
          !s.controls['nav-lift'] &&
          Math.abs(s.controls[first]?.[1] - y) < 1.1 &&
          Math.abs(s.controls[second]?.[1] - y2) < 1.1,
        'Cancel without changing pin order',
      );
      assert(!returned.panel);
      const trace = await page.evaluate(() => window.lifted);
      if (reduced) {
        if (trace.some((f) => f.dragging && Math.abs(f.second - y) < 1.1 && Math.abs(f.first - (y2 - 8)) >= 1.1))
          console.log('Sibling moved before the final pointer sample painted');
        assert(
          trace.every((f) => !f.gliding),
          'Reduced motion skips landing',
        );
        assert(
          trace.every((f) => Math.abs(f.second - y) < 1.1 || Math.abs(f.second - y2) < 1.1),
          'No tween on the displaced row with motion reduced',
        );
      } else {
        assert(
          trace.some((f) => f.gliding),
          'The released pin glides back',
        );
      }
    } finally {
      await page.mouse.up();
    }
    await screen('groups-cancelled' + (reduced ? '-reduced' : ''));
    const after = await page.evaluate(() => window.studioFrame);
    assert(
      after.drawer && !after.navigation.pressed && !after.panel,
      'Cancelled release has no click',
    );
    assert(after.controls[first][1] < after.controls[second][1]);
  }
  await page.evaluate(() => {
    window.lifted = null;
  });
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await until((s) => s.appearance?.reduced === false, 'Restore normal motion');
}
