import { expect, test, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

// While a reply runs, the send button stops it as long as there is nothing to send, and Steer beside
// it shows its word where the composer's row has room for it (requested 2026-12-07).

const form = (page: Page) => page.getByRole('form', { name: 'Message composer', exact: true });
const message = (page: Page) => page.getByLabel('Message', { exact: true });
// The button that ends the composer's row, whatever it does now.
const send = (page: Page) => form(page).locator('.composer-send > button');
const steer = (page: Page) => form(page).getByRole('button', { name: 'Steer', exact: true });
const reply = (page: Page) => page.getByTestId('message').last();
const runs = (page: Page) => page.evaluate(() => localStorage.getItem('test-run-count'));
const stops = (page: Page) => page.evaluate(() => (window as any).cancelCalls?.length ?? 0);

async function open(page: Page, look?: object) {
  await mockDesktop(page, 'capabilities');
  if (look)
    await page.addInitScript(
      (look) => localStorage.setItem('agent-studio.appearance', JSON.stringify(look)),
      look,
    );
  await page.goto('/');
  await chooseTestFolder(page);
}
async function ask(page: Page, text: string) {
  await message(page).fill(text);
  await message(page).press('Enter');
  await expect(reply(page)).toHaveAttribute('data-status', 'running');
}

test('the send button stops a reply until there is something to send @webkit', async ({ page }) => {
  await open(page);
  await expect(send(page)).toHaveAccessibleName('Send message');
  await ask(page, 'Fix the login redirect');
  await expect(send(page)).toHaveCount(1);
  await expect(send(page)).toHaveAccessibleName('Stop response');
  await expect(send(page)).toBeEnabled();

  // Text is something to send, spaces are not, and Enter alone stops nothing.
  await message(page).fill('Then the signup flow');
  await expect(send(page)).toHaveAccessibleName('Queue message');
  await expect(send(page)).toBeEnabled();
  await message(page).fill('  ');
  await expect(send(page)).toHaveAccessibleName('Stop response');
  await message(page).press('Enter');
  expect(await stops(page)).toBe(0);
  await message(page).fill('');

  // So is an image.
  await page.getByLabel('Image files').setInputFiles({
    name: 'pixel.png',
    mimeType: 'image/png',
    buffer: Buffer.from(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGM48SwKAASCAgmosEnqAAAAAElFTkSuQmCC',
      'base64',
    ),
  });
  await expect(send(page)).toHaveAccessibleName('Queue message');
  await expect(send(page)).toBeEnabled();
  await page.getByRole('button', { name: 'Remove pixel.png', exact: true }).click();
  await expect(send(page)).toHaveAccessibleName('Stop response');

  // A stop that fails leaves the reply running, and can be tried again.
  await page.evaluate(() => ((window as any).failCancel = true));
  await send(page).click();
  await expect(page.getByText('could not stop the response')).toBeVisible();
  await expect(send(page)).toHaveAccessibleName('Stop response');
  await expect(send(page)).toBeEnabled();
  await page.evaluate(() => {
    (window as any).failCancel = false;
    (window as any).holdCancel = true;
  });
  await send(page).click();
  await expect(send(page)).toHaveAccessibleName('Stopping…');
  await expect(send(page)).toBeDisabled();
  // What is written meanwhile stays, to send once the reply ended.
  await message(page).fill('Start with the tests');
  await expect(send(page)).toHaveAccessibleName('Stopping…');
  await page.evaluate(() => (window as any).releaseCancel());
  await expect(reply(page)).toHaveAttribute('data-status', 'cancelled');
  await expect(send(page)).toHaveAccessibleName('Send message');
  await expect(send(page)).toBeEnabled();
  await expect(message(page)).toHaveValue('Start with the tests');
  expect([await stops(page), await runs(page)]).toEqual([2, '1']);
});

test('a double click on the send button does one thing @webkit', async ({ page }) => {
  await open(page);
  // Each press lands on the same pixel, whatever the button became meanwhile.
  const press = async (clickCount: number) => {
    await page.mouse.down({ clickCount });
    await page.mouse.up({ clickCount });
  };
  const over = async () => {
    const box = (await send(page).boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  };
  // Stop waits for as long as a double click lasts before it answers. The page times it, since a
  // busy computer only makes that longer.
  await page.evaluate(() => {
    const seen: [string, number][] = ((window as any).stopSeen = []);
    new MutationObserver(() => {
      const stop = document.querySelector<HTMLButtonElement>('.stop-button');
      const state = !stop ? 'none' : stop.disabled ? 'waits' : 'answers';
      if (seen.at(-1)?.[0] !== state) seen.push([state, performance.now()]);
    }).observe(document.querySelector('form.composer')!, {
      attributes: true,
      childList: true,
      subtree: true,
    });
  });
  await message(page).fill('Fix the login redirect');
  await over();
  await press(1);
  await press(2);
  await expect(send(page)).toHaveAccessibleName('Stop response');
  await expect(send(page)).toBeEnabled();
  expect([await runs(page), await stops(page)]).toEqual(['1', 0]);
  const seen = await page.evaluate(() => (window as any).stopSeen as [string, number][]);
  expect(seen.map(([state]) => state)).toEqual(['none', 'waits', 'answers']);
  expect(seen[2][1] - seen[1][1]).toBeGreaterThan(400);

  await message(page).fill('Then the signup flow');
  await over();
  await press(1);
  await press(2);
  const queue = page.getByRole('list', { name: 'Queued messages' });
  await expect(queue.getByRole('listitem')).toHaveCount(1);
  await expect(send(page)).toHaveAccessibleName('Stop response');
  await expect(send(page)).toBeEnabled();
  expect([await runs(page), await stops(page)]).toEqual(['1', 0]);

  // The stopped reply gives the queued message back, and the button would send it again.
  await over();
  await press(1);
  await expect(message(page)).toHaveValue('Then the signup flow');
  await expect(send(page)).toHaveAccessibleName('Send message');
  await expect(send(page)).toBeEnabled();
  await press(2);
  await expect(message(page)).toHaveValue('Then the signup flow');
  expect([await runs(page), await stops(page)]).toEqual(['1', 1]);
  // A click of its own does.
  await press(1);
  await expect.poll(() => runs(page)).toBe('2');
  await expect(message(page)).toHaveValue('');
});

// Steer's button, icon and word as they are drawn.
const drawn = (page: Page) =>
  steer(page).evaluate(async (button) => {
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    const box = ({ left, top, right, bottom }: DOMRect) => ({ left, top, right, bottom });
    const text = document.createRange();
    text.selectNodeContents(button.querySelector('.steer-face')!.lastElementChild!);
    return {
      button: box(button.getBoundingClientRect()),
      icon: box(button.querySelector('svg')!.getBoundingClientRect()),
      word: box(text.getBoundingClientRect()),
    };
  });

for (const [name, look] of [
  ['the usual text', {}],
  ['large text in a wide font', { sizes: { interface: 20 }, fonts: { interface: 'OpenDyslexic' } }],
] as const)
  test(`Steer shows its word where there is room, else its icon alone, in ${name} @webkit`, async ({
    page,
  }) => {
    await open(page, look);
    await ask(page, 'Fix the login redirect');
    await message(page).fill('Also cover the signup flow');
    await page.evaluate(() => document.fonts.ready);
    const shown = [];
    for (let width = 1380; width >= 320; width -= 20) {
      await page.setViewportSize({ width, height: 900 });
      const { button, icon, word } = await drawn(page);
      const at = `at ${width}px`;
      // Whole beside the icon, or out of sight below it: never cut.
      const beside = word.top < button.bottom - 2;
      if (beside) {
        expect(word.top, at).toBeGreaterThanOrEqual(button.top - 1);
        expect(word.bottom, at).toBeLessThanOrEqual(button.bottom + 1);
        expect(word.left - icon.right, at).toBeGreaterThan(4);
        expect(button.right - word.right, at).toBeGreaterThan(4);
      } else {
        expect(button.right - button.left, at).toBeCloseTo(button.bottom - button.top, 0);
        expect(icon.left + icon.right, at).toBeCloseTo(button.left + button.right, 0);
      }
      shown.push(beside);
      await expect(steer(page), at).toBeEnabled();
    }
    expect(new Set(shown).size).toBe(2);
  });

test('a finger finds Steer on a phone without taking its neighbours’ room @webkit', async ({
  page,
}) => {
  await open(page);
  await ask(page, 'Fix the login redirect');
  await message(page).fill('Also cover the signup flow');
  for (const width of [390, 360, 340]) {
    await page.setViewportSize({ width, height: 844 });
    const reach = await steer(page).evaluate((button) => {
      const { left, top, right, bottom } = button.getBoundingClientRect();
      const middle = { x: (left + right) / 2, y: (top + bottom) / 2 };
      const hits = (x: number, y: number) => button.contains(document.elementFromPoint(x, y));
      const along = (dx: number, dy: number) => {
        let far = 0;
        while (hits(middle.x + dx * (far + 1), middle.y + dy * (far + 1))) far++;
        return far;
      };
      const taken = [...document.querySelectorAll('form.composer :is(button, textarea)')]
        .filter((other) => other !== button)
        .filter((other) => {
          const { left, top, right, bottom } = other.getBoundingClientRect();
          for (let x = left + 1; x < right; x += 3)
            for (let y = top + 1; y < bottom; y += 3) if (hits(x, y)) return true;
          return false;
        });
      return {
        wide: along(-1, 0) + along(1, 0),
        high: along(0, -1) + along(0, 1),
        taken: taken.length,
      };
    });
    expect(reach.wide, `at ${width}px`).toBeGreaterThanOrEqual(43);
    expect(reach.high, `at ${width}px`).toBeGreaterThanOrEqual(43);
    expect(reach.taken, `at ${width}px`).toBe(0);
  }
});
