// Width of rendered button text in physical device pixels.
export async function sample(page, clip, path) {
  // A fixed wall-clock delay can end before the next GPUI draw when
  // several emulated phones share the Windows compositor. Wait for both
  // the canvas draw and the following presentation, then sample once.
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
  );
  const png = await page.screenshot({ path, scale: 'device', clip });
  return page.evaluate(async (data) => {
    const img = new Image();
    img.src = 'data:image/png;base64,' + data;
    await img.decode();
    const canvas = document.createElement('canvas');
    canvas.width = img.width;
    canvas.height = img.height;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(img, 0, 0);
    const { width, height } = canvas;
    const pixels = ctx.getImageData(0, 0, width, height).data;
    // The button has a leading icon. Sample only its lime text, away from
    // the outline and icon. A change to the button fill cannot pass.
    const columns = [];
    for (let x = 40; x < width; x++) {
      for (let y = 0; y < height; y++) {
        const i = (width * y + x) * 4;
        const green = pixels[i + 1];
        if (green > 135 && green - pixels[i + 2] > 28) {
          columns.push(x);
          break;
        }
      }
    }
    return { width, height, ink: columns.at(-1) - columns[0] + 1 };
  }, png.toString('base64'));
}
