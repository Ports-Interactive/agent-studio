// Independent graphics control for the rotation assertion. There is no app,
// Rust, surface library, WebKit workaround, service worker or test relay here.
import { strict as assert } from 'node:assert';
import { chromium, webkit } from 'playwright';
import { launch, phone } from '../../qa/phone.mjs';

async function colors(browser, replace) {
  const context = await browser.newContext(phone);
  try {
    const page = await context.newPage();
    await page.setContent(
      '<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover"><style>html,body,canvas{width:100%;height:100%;margin:0;display:block;background:#111113}</style>',
    );
    const values = [];
    for (const [index, [width, height]] of [
      [390, 844],
      [844, 390],
      [390, 844],
    ].entries()) {
      await page.setViewportSize({ width, height });
      const readback = await page.evaluate(
        async ({ index, replace }) => {
          let canvas = document.querySelector('canvas');
          if (!canvas || replace) {
            canvas = document.createElement('canvas');
            document.body.replaceChildren(canvas);
          }
          canvas.width = innerWidth * devicePixelRatio;
          canvas.height = innerHeight * devicePixelRatio;
          const gl = canvas.getContext('webgl2', { alpha: false, antialias: false });
          if (!gl) throw Error('No GL2 context');
          const color = [0, 0, 0];
          color[index] = 1;
          gl.viewport(0, 0, canvas.width, canvas.height);
          for (let i = 0; i < 3; i++) {
            await new Promise((resolve) => requestAnimationFrame(resolve));
            gl.clearColor(...color, 1);
            gl.clear(gl.COLOR_BUFFER_BIT);
          }
          const values = new Uint8Array(4);
          gl.readPixels(1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, values);
          await new Promise((resolve) => requestAnimationFrame(resolve));
          return [...values.slice(0, 3)];
        },
        { index, replace },
      );
      await page.waitForTimeout(160);
      const png = await page.screenshot({ clip: { x: 20, y: 20, width: 12, height: 12 } });
      const displayed = await page.evaluate(async (data) => {
        const image = new Image();
        image.src = 'data:image/png;base64,' + data;
        await image.decode();
        const brush = document.createElement('canvas').getContext('2d');
        brush.drawImage(image, 0, 0);
        return [...brush.getImageData(3, 3, 1, 1).data.slice(0, 3)];
      }, png.toString('base64'));
      assert(readback[index] > 245, 'The GL framebuffer should contain the selected channel');
      values.push({ readback, displayed });
    }
    return values;
  } finally {
    await context.close();
  }
}

for (const engine of [chromium, webkit]) {
  const browser = await launch(engine);
  try {
    for (const replace of [true, false]) {
      const samples = await colors(browser, replace);
      console.log(
        engine.name(),
        replace ? 'new canvas' : 'resized canvas',
        JSON.stringify(samples),
      );
      assert(
        samples.every(({ readback, displayed }) =>
          displayed.every((value, index) => Math.abs(value - readback[index]) <= 5),
        ),
        engine.name() + ' did not present the WebGL clear after rotation',
      );
    }
  } finally {
    await browser.close();
  }
}
