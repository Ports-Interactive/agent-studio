import { expect, test, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import {
  reasoningLevels as names,
  reasoningPicker as picker,
  reasoningSlider as slider,
} from './reasoning-helper';

async function pick(page: Page, label: string, name: string) {
  await page.getByRole('combobox', { name: label, exact: true }).click();
  await page.getByRole('option', { name, exact: true }).click();
}
const popover = (page: Page) => page.locator('.picker-popover:popover-open');
const chosen = (page: Page) => page.locator('.slider-names > .chosen');
async function expectReasoning(page: Page, name: string) {
  await expect(slider(page)).toHaveAttribute('aria-valuetext', name);
  await expect(chosen(page)).toHaveText(name);
  await expect(picker(page)).toHaveText(name);
}
// Where a stop lies on the track: the thumb's center rests on it.
async function stopPoint(page: Page, stop: number) {
  const box = (await page.locator('.slider-track').boundingBox())!;
  const count = await names(page).count();
  const thumb = await page
    .locator('.choice-slider')
    .evaluate((element) => parseFloat(getComputedStyle(element).getPropertyValue('--thumb')));
  return {
    x: box.x + thumb / 2 + ((box.width - thumb) * stop) / (count - 1),
    y: box.y + box.height / 2,
  };
}
async function thumbCenter(page: Page) {
  const box = (await page.locator('.slider-thumb').boundingBox())!;
  return box.x + box.width / 2;
}
const settled = (page: Page) =>
  page.evaluate(() => Promise.all(document.getAnimations().map((a) => a.finished)));
async function claude(page: Page, model = 'Opus', levels?: string[]) {
  await mockDesktop(page);
  if (levels)
    await page.addInitScript((levels) => {
      localStorage.setItem(
        'test-claude-models',
        JSON.stringify([
          { id: '', name: 'CLI default', reasoningLevels: [], defaultReasoning: '' },
          { id: 'opus', name: 'Opus', reasoningLevels: levels, defaultReasoning: '' },
        ]),
      );
    }, levels);
  await page.goto('/');
  await chooseTestFolder(page);
  await pick(page, 'Agent', 'Claude');
  await pick(page, 'Model', model);
}

test('the Reasoning picker opens a slider over the model levels @webkit', async ({ page }) => {
  await claude(page);
  await expect(picker(page)).toHaveText('Medium');
  await expect(slider(page)).toHaveCount(0);

  // The slider opens with focus, and each step is chosen at once.
  await picker(page).click();
  await expect(slider(page)).toBeFocused();
  await expect(names(page)).toHaveText(['Default', 'Low', 'Medium', 'High', 'Max']);
  await expectReasoning(page, 'Medium');
  await page.keyboard.press('ArrowRight');
  await expectReasoning(page, 'High');
  await page.keyboard.press('Home');
  await expectReasoning(page, 'Default');
  await page.keyboard.press('End');
  await expectReasoning(page, 'Max');
  await page
    .getByRole('form', { name: 'Message composer', exact: true })
    .screenshot({ path: 'artifacts/reasoning-slider-composer.png' });
  await page.keyboard.press('Escape');
  await expect(slider(page)).toHaveCount(0);
  await expect(picker(page)).toBeFocused();
  await expect(picker(page)).toHaveText('Max');

  // From the keyboard, Enter opens it and closes it again.
  await page.keyboard.press('Enter');
  await expect(slider(page)).toBeFocused();
  await page.keyboard.press('ArrowLeft');
  await expectReasoning(page, 'High');
  await page.keyboard.press('Enter');
  await expect(slider(page)).toHaveCount(0);
  await expect(picker(page)).toBeFocused();

  // A click on a name or along the track chooses that stop and keeps the slider open.
  await picker(page).click();
  await names(page).filter({ hasText: /^Low$/ }).click();
  await expectReasoning(page, 'Low');
  let point = await stopPoint(page, 3);
  await page.mouse.click(point.x, point.y + 2);
  await expectReasoning(page, 'High');
  await expect(slider(page)).toBeFocused();

  // A drag holds the thumb under the pointer, then settles on the nearest stop.
  point = await stopPoint(page, 3);
  await page.mouse.move(point.x, point.y);
  await page.mouse.down();
  const end = await stopPoint(page, 4);
  const between = point.x + (end.x - point.x) * 0.4;
  await page.mouse.move(between, point.y, { steps: 4 });
  expect(Math.abs((await thumbCenter(page)) - between)).toBeLessThan(1.5);
  await expectReasoning(page, 'High');
  await page.mouse.move(end.x + 40, point.y, { steps: 4 });
  await expectReasoning(page, 'Max');
  await page.mouse.up();
  await settled(page);
  expect(Math.abs((await thumbCenter(page)) - end.x)).toBeLessThan(1);
  await popover(page).screenshot({ path: 'artifacts/reasoning-slider-open.png' });

  // The trigger closes it, and so does a click elsewhere.
  await picker(page).click();
  await expect(slider(page)).toHaveCount(0);
  await expect(picker(page)).toBeFocused();
  await picker(page).click();
  await expect(slider(page)).toBeVisible();
  await page.getByLabel('Message', { exact: true }).click();
  await expect(slider(page)).toHaveCount(0);

  await page.getByLabel('Message', { exact: true }).fill('Think hard');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.locator('[data-testid="message"][data-status="complete"]')).toHaveCount(2);
  expect(
    await page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request')!).agent),
  ).toMatchObject({ provider: 'claude', model: 'opus', reasoning: 'max' });
});

test('the slider stays where it opened while the level’s name grows and shrinks @webkit', async ({
  page,
}) => {
  // Wide enough that the window's edge does not hold the popover in place.
  await page.setViewportSize({ width: 1700, height: 900 });
  await claude(page, 'Opus', ['low', 'medium', 'high', 'xhigh', 'max']);
  await picker(page).click();
  await expect(slider(page)).toBeFocused();
  // A trigger of another width places its popover again in the next frame.
  const places = async () => {
    await page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
    return page.evaluate(() => {
      const box = (selector: string) => {
        const { left, right, top } = document.querySelector(selector)!.getBoundingClientRect();
        return { left, right, top };
      };
      return {
        panel: box('.picker-popover:popover-open'),
        trigger: box('[role="combobox"][aria-label="Reasoning"]'),
      };
    });
  };
  const opened = await places();
  expect(opened.panel.right).toBeCloseTo(opened.trigger.right, 0);
  expect(opened.panel.right).toBeLessThan(1700 - 50);
  const starts = new Set<number>();
  await page.keyboard.press('Home');
  for (const name of ['Default', 'Low', 'Medium', 'High', 'Extra high', 'Max']) {
    await expectReasoning(page, name);
    const now = await places();
    expect(now.panel).toEqual(opened.panel);
    starts.add(Math.round(now.trigger.left));
    await page.keyboard.press('ArrowRight');
  }
  expect(starts.size).toBeGreaterThan(3);
  // So a drag keeps the thumb under the pointer from the last stop to the first.
  const from = await stopPoint(page, 5);
  const to = await stopPoint(page, 0);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  for (let step = 1; step <= 12; step++) {
    const x = from.x + ((to.x - from.x) * step) / 12;
    await page.mouse.move(x, from.y);
    expect((await places()).panel).toEqual(opened.panel);
    expect(Math.abs((await thumbCenter(page)) - x)).toBeLessThan(1.5);
  }
  await expectReasoning(page, 'Default');
  await page.mouse.up();
});

test('the thumb and fill glide between stops and follow a drag at once', async ({ page }) => {
  await claude(page);
  await picker(page).click();
  await expect(slider(page)).toBeFocused();
  const runner = page.locator('.slider-runner');
  const fill = page.locator('.slider-fill');
  const glides = (locator: typeof runner) =>
    locator.evaluate((element) =>
      element
        .getAnimations()
        .filter((a) => (a as CSSTransition).transitionProperty === 'transform')
        .map((a) => a.playState),
    );
  await page.keyboard.press('End');
  expect(await glides(runner)).toEqual(['running']);
  expect(await glides(fill)).toEqual(['running']);
  await settled(page);
  expect(await glides(runner)).toEqual([]);

  // A dragged thumb moves with the pointer, without a glide behind it.
  const start = await stopPoint(page, 4);
  await page.mouse.move(start.x, start.y);
  await page.mouse.down();
  await page.mouse.move(start.x - 30, start.y, { steps: 3 });
  expect(await glides(runner)).toEqual([]);
  await page.mouse.up();
  expect(await glides(runner)).toEqual(['running']);
  await settled(page);

  // Reduced motion moves it at once.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.keyboard.press('Home');
  await expectReasoning(page, 'Default');
  expect(await glides(runner)).toEqual([]);
});

test('/reasoning opens the slider and keeps the draft', async ({ page }) => {
  await claude(page);
  const input = page.getByLabel('Message', { exact: true });
  await input.fill('/reasoning keep this draft');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(slider(page)).toBeFocused();
  await expect(input).toHaveValue('keep this draft');
  await page.keyboard.press('End');
  await expectReasoning(page, 'Max');
  // Enter closes it. It lies within the composer, whose message it leaves unsent.
  await page.keyboard.press('Enter');
  await expect(slider(page)).toHaveCount(0);
  await expect(input).toHaveValue('keep this draft');
  await expect(page.locator('.message')).toHaveCount(0);
  expect(await page.evaluate(() => localStorage.getItem('test-last-request'))).toBeNull();
});

test('seven levels keep their names apart in light @webkit', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('agent-studio.theme', 'light'));
  await claude(page, 'Opus', ['low', 'medium', 'high', 'xhigh', 'max', 'ultra']);
  await picker(page).click();
  await expect(names(page)).toHaveText([
    'Default',
    'Low',
    'Medium',
    'High',
    'Extra high',
    'Max',
    'Ultra',
  ]);
  await expectApart(page);
  await popover(page).screenshot({ path: 'artifacts/reasoning-slider-light.png' });
});

// Every name sits inside the popover without touching its neighbors, on as many lines as it takes.
async function expectApart(page: Page, lines = 1) {
  const panel = (await popover(page).boundingBox())!;
  const boxes = await names(page).evaluateAll((spans) =>
    spans.map((span) => {
      const { left, right, top, bottom } = span.getBoundingClientRect();
      return { left, right, top, bottom };
    }),
  );
  const tops = [...new Set(boxes.map((box) => Math.round(box.top)))].sort((a, b) => a - b);
  expect(tops).toHaveLength(lines);
  for (const box of boxes) {
    expect(box.left).toBeGreaterThanOrEqual(panel.x);
    expect(box.right).toBeLessThanOrEqual(panel.x + panel.width);
    expect(box.bottom).toBeLessThanOrEqual(panel.y + panel.height);
  }
  // The names take turns on the lines, so each follows the one that many before it.
  for (let i = lines; i < boxes.length; i++) {
    expect(boxes[i].top).toBeCloseTo(boxes[i - lines].top, 0);
    expect(boxes[i].left - boxes[i - lines].right).toBeGreaterThanOrEqual(lines > 1 ? 3 : 4);
  }
  for (let i = 1; i < lines; i++)
    expect(boxes[i].top).toBeGreaterThanOrEqual(boxes[i - 1].bottom - 1);
}

test('larger text and a wide font give the names the lines they need @webkit', async ({ page }) => {
  await claude(page, 'Opus', ['low', 'medium', 'high', 'xhigh', 'max', 'ultra']);
  const shown = async (width: number, look: object, lines: number) => {
    await page.evaluate(
      (look) => localStorage.setItem('agent-studio.appearance', JSON.stringify(look)),
      look,
    );
    await page.setViewportSize({ width, height: 800 });
    await page.reload();
    await chooseTestFolder(page);
    await pick(page, 'Agent', 'Claude');
    await pick(page, 'Model', 'Opus');
    await picker(page).scrollIntoViewIfNeeded();
    await picker(page).click();
    await expect(slider(page)).toBeFocused();
    await expect.poll(() => names(page).count()).toBe(7);
    await expectApart(page, lines);
  };
  // A desktop's popover widens with the text, and a phone's has only so much room.
  await shown(1380, { sizes: { interface: 20 } }, 1);
  await shown(390, { sizes: { interface: 16 } }, 2);
  await shown(360, { sizes: { interface: 16 }, fonts: { interface: 'OpenDyslexic' } }, 3);
  // A name on any line chooses its own stop.
  for (const name of ['Extra high', 'Medium']) {
    await page.locator('.slider-names').getByText(name, { exact: true }).click();
    await expectReasoning(page, name);
  }
  await popover(page).screenshot({ path: 'artifacts/reasoning-slider-lines.png' });
});

test.describe('on a phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });

  test('a tap or a finger along the track chooses a stop @webkit', async ({ page }) => {
    await claude(page, 'Opus', ['low', 'medium', 'high', 'xhigh', 'max', 'ultra']);
    await picker(page).scrollIntoViewIfNeeded();
    await picker(page).tap();
    await expect(slider(page)).toBeVisible();
    await expectApart(page);
    let point = await stopPoint(page, 3);
    await page.touchscreen.tap(point.x, point.y);
    await expectReasoning(page, 'High');
    const name = (await names(page).nth(1).boundingBox())!;
    await page.touchscreen.tap(name.x + name.width / 2, name.y + name.height / 2);
    await expectReasoning(page, 'Low');
    await page.screenshot({ path: 'artifacts/reasoning-slider-phone.png' });

    // A finger dragged along the track takes the stops it passes.
    const finger = async (type: string, stop: number) => {
      point = await stopPoint(page, stop);
      await page.locator('.slider-area').dispatchEvent(type, {
        pointerId: 7,
        pointerType: 'touch',
        isPrimary: true,
        button: type === 'pointerdown' ? 0 : -1,
        buttons: type === 'pointerup' ? 0 : 1,
        clientX: point.x,
        clientY: point.y,
        bubbles: true,
      });
    };
    await finger('pointerdown', 0);
    await expectReasoning(page, 'Default');
    await finger('pointermove', 2);
    await expectReasoning(page, 'Medium');
    await finger('pointermove', 6);
    await expectReasoning(page, 'Ultra');
    await finger('pointerup', 6);
    await expect(slider(page)).toBeVisible();
  });
});
