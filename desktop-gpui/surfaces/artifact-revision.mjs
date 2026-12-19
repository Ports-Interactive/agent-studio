// Drive the real WebAssembly transport and opaque artifact frame. Generate the
// source inside the page so Playwright never serializes a large app payload.
import { expect } from '@playwright/test';
import assert from 'node:assert/strict';

export async function artifactRevision({
  page,
  preview,
  dimensions,
  mobile,
  name,
  clear,
  checkCount,
}) {
  const id = 'diagram';
  const count = 11 * 1024 * 1024;
  const before = page.viewportSize();
  await page.evaluate(
    ({ id, count, dimensions }) => {
      const source =
        '<div style="height:180px;overflow:auto" id="inside"><svg xmlns="http://www.w3.org/2000/svg" width="1900" height="3100">' +
        '<metadata>' +
        'a'.repeat(count) +
        '☀</metadata><text y="30" id="tail">Diagram</text></svg></div>' +
        '<button onclick="this.textContent=\'Clicked\'">SVG</button><div style="height:3000px"></div>' +
        '<script>parent.postMessage({type:"studio-screen",method:"jobs",id:91},"*");<\/script>';
      driver.open(id, 'artifact', source);
      driver.position(id, ...dimensions);
    },
    { id, count, dimensions },
  );
  await checkCount(id, 'ready', 1);
  const inside = () => preview().locator('#inside');
  await expect(preview().locator('#tail')).toHaveText('Diagram');
  const svg = await preview()
    .locator('svg')
    .evaluate((element) => {
      const value = element.querySelector('metadata').textContent;
      return [element.namespaceURI, value.length, value.endsWith('☀')];
    });
  assert.deepEqual(svg, ['http://www.w3.org/2000/svg', count + 1, true]);
  const button = preview().getByRole('button', { name: 'SVG' });
  if (mobile) await button.tap();
  else await button.click();
  await expect(preview().getByRole('button')).toHaveText('Clicked');
  await inside().evaluate((element) => {
    element.scrollTop = 621;
    element.scrollLeft = 234;
    scrollTo(0, 190);
  });
  await page.waitForFunction(
    (id) =>
      events.some(
        (event) =>
          event.surface === id &&
          event.kind === 'scroll' &&
          event.places.some((p) => p.path.length && p.x === 234 && p.y === 621) &&
          event.places.some((p) => !p.path.length && p.y === 190),
      ),
    id,
  );
  await page.evaluate((id) => driver.hide(id), id);
  if (mobile) await page.setViewportSize({ width: before.height, height: before.width });
  const size = mobile ? [0, 0, before.height, before.width] : dimensions;
  await page.evaluate(
    ({ id, size }) => {
      driver.position(id, ...size);
      driver.reload(id);
    },
    { id, size },
  );
  await checkCount(id, 'ready', 2);
  await expect
    .poll(() => inside().evaluate((element) => [element.scrollLeft, element.scrollTop, scrollY]))
    .toEqual([234, 621, 190]);
  // Replacing the same key must revoke the old document and reset the scroll
  // even when its dimensions and element paths happen to match.
  await page.evaluate(
    ({ id, size }) => {
      driver.open(
        id,
        'artifact',
        '<div id="inside" style="height:180px;overflow:auto"><div style="height:3100px;width:1900px">Replaced</div></div><div style="height:3000px"></div>',
      );
      driver.position(id, ...size);
    },
    { id, size },
  );
  await checkCount(id, 'ready', 3);
  await expect(inside()).toHaveText('Replaced');
  assert.deepEqual(
    await inside().evaluate((element) => [element.scrollLeft, element.scrollTop, scrollY]),
    [0, 0, 0],
  );
  assert.equal(
    await page.evaluate(() =>
      events.some((e) => e.kind === 'request' || e.kind === 'action' || e.kind === 'external'),
    ),
    false,
  );
  await clear();
  if (mobile) await page.setViewportSize(before);
  console.log(name + ' large SVG, isolated input, nested scroll, restoration and revision passed');
}
