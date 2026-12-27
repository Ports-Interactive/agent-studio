import { test, expect, type Locator, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

/** A reply with the visual `source`, and what of it shows. */
async function shown(page: Page, source: string) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  await page.getByLabel('Message', { exact: true }).fill('Show it');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  await page.evaluate((source) => {
    const tell = window as any;
    tell.emitCapability({
      kind: 'visualization',
      visualization: { id: 'it', title: 'It', revision: 1, source },
    });
    tell.emitCapability({ kind: 'text', text: 'See.\n\n<!-- visualize:it -->\n\nThat is it.' });
    tell.finishCapabilities('complete');
  }, source);
  return page.frameLocator('iframe[title="It visualization"]');
}
const styleOf = (element: Locator, name: string) =>
  element.evaluate((el, name) => getComputedStyle(el).getPropertyValue(name), name);

test('a visual made with the kit draws, tells its values and takes the theme @webkit', async ({
  page,
}) => {
  const frame = await shown(page, readFileSync('native/pictures/samples/late.html', 'utf8'));
  const [water, wind] = [frame.locator('#water'), frame.locator('#wind')];
  await expect(water.locator('.k-line')).toHaveCount(1);
  await expect(wind.locator('.k-bar')).toHaveCount(24);
  await expect(frame.locator('.v-says')).toHaveText(
    'The strongest wind stands at 17:00, 3 hours late.',
  );
  // Both tell the same hour wherever one of them is pointed at.
  await wind.hover({ position: { x: 200, y: 50 } });
  const hour = await wind.locator('.k-tip small').textContent();
  expect(hour).toMatch(/^\d\d:00$/);
  await expect(water.locator('.k-tip small')).toHaveText(hour!);
  await expect(wind.locator('.k-tip b')).toHaveText(/ m\/s$/);
  await water.focus();
  await page.keyboard.press('ArrowRight');
  await expect(water.locator('.k-tip small')).not.toHaveText(hour!);
  // Its tabs choose by themselves, and say so.
  const here = frame.getByRole('tab', { name: 'At the harbour' });
  await here.click();
  await expect(here).toHaveAttribute('aria-selected', 'true');
  await expect(frame.locator('.v-says')).toContainText('14:00, where it was measured');
  // It is as wide as its page, and draws itself anew as that narrows.
  const wide = await water.locator('svg').first().getAttribute('width');
  await page.setViewportSize({ width: 620, height: 900 });
  await expect.poll(() => water.locator('svg').first().getAttribute('width')).not.toBe(wide);
  const dark = await styleOf(here, 'color');
  await page.evaluate(() => {
    localStorage.setItem('agent-studio.theme', 'light');
    dispatchEvent(new StorageEvent('storage', { key: 'agent-studio.theme' }));
  });
  await expect(frame.getByRole('tab', { name: 'At the harbour' })).not.toHaveCSS('color', dark);
});

test('lights that come at different times breathe together @webkit', async ({ page }) => {
  const frame = await shown(
    page,
    `<main class="kit"><i class="k-led going"></i><p id="later"></p></main><script>
      setTimeout(() => (document.getElementById('later').innerHTML =
        '<i class="k-led going"></i><i class="light work"></i>'), 600);
    </script>`,
  );
  await expect(frame.locator('i')).toHaveCount(3);
  const began = () =>
    frame.locator('.kit').evaluate((kit) =>
      [...kit.querySelectorAll('i')].map((light) => {
        const [moves] = light.getAnimations();
        return [(moves as CSSAnimation).animationName, moves.startTime];
      }),
    );
  await expect.poll(began).toEqual(Array(3).fill(['k-breathe', 0]));
});

test("a visual without the kit keeps its own names, and the page's rules win over the kit's", async ({
  page,
}) => {
  const own = `<div class="tabs switch field" id="own">Mine</div><button>Go</button>`;
  const frame = await shown(page, own);
  await expect(frame.locator('#own')).toBeVisible();
  expect(await styleOf(frame.locator('#own'), 'display')).toBe('block');
  expect(await frame.locator('body').evaluate(() => 'kit' in window)).toBe(false);
  await page.evaluate(
    (source) => {
      (window as any).emitCapability({
        kind: 'visualization',
        visualization: { id: 'it', title: 'It', revision: 2, source },
      });
    },
    `<style>* { margin: 0; padding: 0 } .mine { padding: 40px }</style><main class="kit">
    <section class="k-card" id="card">Kept</section><section class="k-card mine" id="mine">Mine</section></main>`,
  );
  await expect(frame.locator('#card')).toBeVisible();
  expect(await styleOf(frame.locator('#card'), 'padding-left')).toBe('16px');
  expect(await styleOf(frame.locator('#mine'), 'padding-left')).toBe('40px');
});
