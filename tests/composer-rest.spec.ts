import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

/**
 * On a phone, an open chat's composer rests as one line while nobody writes in it, and opens again
 * when its field is used (pull request #4). The button that sends or stops stays beside the line,
 * and the usage bars below it without their labels (requested 2026-12-08).
 */
test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

const field = (page: Page) => page.getByLabel('Message', { exact: true });
const lines = (page: Page) =>
  field(page).evaluate(
    (input) => (input.clientHeight - 2) / parseFloat(getComputedStyle(input).lineHeight),
  );
const area = (page: Page) => page.locator('.composer-area');
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const picker = (page: Page, name: string) => page.getByRole('combobox', { name, exact: true });
const barsOf = '.usage-strip .limit-bar';
const bars = (page: Page) => area(page).locator(barsOf);
const answer = (page: Page) => page.locator('.message:not(.user) .prose').last();
const sent = (page: Page) =>
  page.evaluate(() =>
    ((window as any).runRequests ?? []).map((r: any) => r.messages.at(-1).text as string),
  );

async function expectRest(page: Page) {
  await expect(area(page)).toHaveClass(/\bat-rest\b/);
  await expect(area(page).locator('.send-button')).toBeVisible();
  await expect(bars(page)).toHaveCount(3);
  for (const bar of await bars(page).all()) await expect(bar).toBeVisible();
  for (const label of await area(page).locator('.usage-bar-heading').all())
    await expect(label).toBeHidden();
  await expect(button(page, 'Attach images')).toBeHidden();
  await expect(picker(page, 'Model')).toBeHidden();
}
async function expectOpen(page: Page) {
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await expect.poll(() => lines(page)).toBeCloseTo(1, 1);
  await expect(button(page, 'Attach images')).toBeVisible();
  for (const label of await area(page).locator('.usage-bar-heading').all())
    await expect(label).toBeVisible();
}
// Where the bars are, and across the composer the start of the field's text and the send button,
// which opening it leaves there.
const places = (page: Page) =>
  area(page).evaluate((area, barsOf) => {
    const input = area.querySelector('textarea')!;
    const start =
      input.getBoundingClientRect().left + parseFloat(getComputedStyle(input).paddingLeft);
    const bars = [...area.querySelectorAll(barsOf)].map((bar) => {
      const { x, y, width } = bar.getBoundingClientRect();
      return [x, y, width].map(Math.round);
    });
    const button = Math.round(area.querySelector('.send-button')!.getBoundingClientRect().x);
    return { start: Math.round(start), button, bars };
  }, barsOf);

async function open(page: Page) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
}
// Sends what the field is given with the button, as a phone does.
async function send(page: Page, text: string) {
  const before = (await sent(page)).length;
  await field(page).fill(text);
  await button(page, 'Send message').tap();
  await expect.poll(async () => (await sent(page)).length).toBe(before + 1);
}
const finish = (page: Page, text = 'Run `npm run dev`.') =>
  page.evaluate((text) => {
    (window as any).emitCapability({ kind: 'text', text });
    (window as any).finishCapabilities('complete');
  }, text);
async function openChat(page: Page) {
  await open(page);
  await send(page, 'How do I run it?');
  await finish(page);
  await expect(button(page, 'Send message')).toBeVisible();
  await expectRest(page);
}

test('a phone rests an open chat’s composer until it is used @webkit', async ({ page }) => {
  await open(page);
  // A new chat keeps its whole composer, whose tools set it up.
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await expect(button(page, 'Attach images')).toBeVisible();

  await field(page).tap();
  await send(page, 'How do I run it?');
  // Sent with the button, it rests at once, with Stop beside the line while the reply runs.
  await expectRest(page);
  await expect.poll(() => lines(page)).toBeCloseTo(1, 1);
  const stop = (await button(page, 'Stop response').boundingBox())!;
  const line = (await field(page).boundingBox())!;
  expect(Math.abs(line.y + line.height / 2 - (stop.y + stop.height / 2))).toBeLessThan(1);
  await page.screenshot({ path: 'artifacts/composer-rest-running.png' });

  // The reply's end turns it into Send, where it was, and moves nothing.
  const running = (await page.locator('.composer').boundingBox())!;
  await finish(page);
  await expect(button(page, 'Send message')).toBeVisible();
  await expectRest(page);
  expect(await button(page, 'Send message').boundingBox()).toEqual(stop);
  expect(await page.locator('.composer').boundingBox()).toEqual(running);
  expect(running.height).toBeLessThan(60);
  await page.screenshot({ path: 'artifacts/composer-rest-idle.png' });

  // Its field opens it, with the keyboard, and a tap on the conversation rests it again. The bars
  // stay where they are, and nothing moves sideways.
  const resting = await places(page);
  await field(page).tap();
  await expectOpen(page);
  await expect(field(page)).toBeFocused();
  expect(await places(page)).toEqual(resting);
  await page.screenshot({ path: 'artifacts/composer-rest-open.png' });
  await answer(page).tap();
  await expectRest(page);
  // The field is the whole line, out to the composer's border.
  for (const edge of ['top', 'bottom'] as const) {
    const box = (await page.locator('.composer').boundingBox())!;
    await page.touchscreen.tap(box.x + 120, edge === 'top' ? box.y + 3 : box.y + box.height - 3);
    await expectOpen(page);
    await answer(page).tap();
    await expectRest(page);
  }

  // A dialog the composer opens leaves it open beneath, and gives focus back to it on closing.
  await field(page).tap();
  await button(page, 'Templates').tap();
  await expect(page.getByRole('heading', { name: 'Input templates', exact: true })).toBeVisible();
  await page.getByRole('dialog').getByRole('heading', { name: 'Input templates' }).tap();
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('heading', { name: 'Input templates', exact: true })).toBeHidden();
  await expectOpen(page);

  // Choosing in one of its lists keeps it open, though the option closed its list as it was chosen.
  await picker(page, 'Model').tap();
  await page.getByRole('option', { name: 'GPT-5.6 Sol', exact: true }).click();
  await expect(picker(page, 'Model')).toHaveAttribute('title', 'Model · GPT-5.6 Sol');
  await expectOpen(page);

  // Stop, tapped beside the resting line, stops the reply: the composer stays where it is.
  await send(page, 'Keep going');
  await expect(button(page, 'Stop response')).toBeEnabled();
  await expectRest(page);
  await button(page, 'Stop response').tap();
  await expect.poll(() => page.evaluate(() => (window as any).cancelCalls?.length ?? 0)).toBe(1);
  await expectRest(page);
});

test('a resting draft shows how it starts, goes on at its end and goes out beside the line @webkit', async ({
  page,
}) => {
  await openChat(page);
  // Longer than the open field, which scrolls to the caret as it is written.
  const draft = ['One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight'].join('\n');
  await field(page).tap();
  for (const [index, line] of draft.split('\n').entries()) {
    if (index) await page.keyboard.press('Enter');
    await page.keyboard.type(line);
  }
  const scrolled = () =>
    field(page).evaluate(({ scrollTop, scrollHeight, clientHeight }) => ({
      top: scrollTop,
      left: scrollHeight - clientHeight - scrollTop,
    }));
  expect((await scrolled()).top).toBeGreaterThan(50);
  await answer(page).tap();
  await expectRest(page);
  await expect(field(page)).toHaveValue(draft);
  await expect.poll(async () => (await scrolled()).top).toBe(0);
  await page.screenshot({ path: 'artifacts/composer-rest-draft.png' });

  // Wherever the finger lands on the line, the draft goes on at its end, which is in view.
  const line = (await field(page).boundingBox())!;
  await page.touchscreen.tap(line.x + 30, line.y + line.height / 2);
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await expect(field(page)).toBeFocused();
  await expect.poll(async () => (await scrolled()).left).toBeLessThan(2);
  await page.keyboard.type(' and nine');
  await expect(field(page)).toHaveValue(`${draft} and nine`);

  // Left again, the button beside the line sends all of it and turns into Stop there.
  await answer(page).tap();
  await expectRest(page);
  const place = await button(page, 'Send message').boundingBox();
  await button(page, 'Send message').tap();
  await expect.poll(async () => (await sent(page)).at(-1)).toBe(`${draft} and nine`);
  await expect(button(page, 'Stop response')).toBeVisible();
  expect(await button(page, 'Stop response').boundingBox()).toEqual(place);
  await expect(field(page)).toHaveValue('');
  await expectRest(page);
});

test('a command or a message the composer keeps leaves it open @webkit', async ({ page }) => {
  await openChat(page);
  const list = page.locator('.picker-popover:popover-open');
  // Sent with the button, a command shows its picker, which is one of the composer's own.
  await field(page).tap();
  await field(page).fill('/model');
  await button(page, 'Send message').tap();
  await expect(list.getByRole('option', { name: 'GPT-5.6 Sol', exact: true })).toBeVisible();
  await expect(field(page)).toHaveValue('');
  await expectOpen(page);
  await page.keyboard.press('Escape');
  await expect(list).toHaveCount(0);

  // So does one left in the resting line, whose composer opens for it.
  await field(page).tap();
  await field(page).fill('/reasoning');
  await answer(page).tap();
  await expectRest(page);
  await button(page, 'Send message').tap();
  await expect(page.getByRole('slider', { name: 'Reasoning', exact: true })).toBeVisible();
  await expectOpen(page);
  await page.keyboard.press('Escape');

  // A message that stayed keeps the composer as it was, with the reason.
  await field(page).tap();
  await field(page).fill('/nope and the rest of it');
  await button(page, 'Send message').tap();
  await expect(area(page).getByRole('alert')).toContainText('/nope is unavailable');
  await expect(field(page)).toHaveValue('/nope and the rest of it');
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);

  // A window a command opens leaves it open beneath, with the rest of the draft.
  await field(page).tap();
  await field(page).fill('/instructions and the rest of it');
  await button(page, 'Send message').tap();
  const instructions = page.getByRole('dialog', { name: 'Chat instructions' });
  await instructions.getByRole('heading').first().tap();
  await button(page, 'Close chat instructions').tap();
  await expect(instructions).toHaveCount(0);
  await expect(field(page)).toHaveValue('and the rest of it');
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  expect(await sent(page)).toEqual(['How do I run it?']);
});

test('a message queued behind a reply or steered into it rests the composer @webkit', async ({
  page,
}) => {
  await open(page);
  await send(page, 'How do I run it?');
  await page.evaluate(() => (window as any).emitCapability({ kind: 'text', text: 'Looking…' }));
  await expectRest(page);
  // Each time it opens or rests, which it does once for each message.
  await area(page).evaluate((area) => {
    const seen: string[] = ((window as any).seen = []);
    new MutationObserver(() => {
      const now = area.classList.contains('at-rest') ? 'rest' : 'open';
      if (seen.at(-1) !== now) seen.push(now);
    }).observe(area, { attributes: true, attributeFilter: ['class'] });
  });
  await field(page).tap();
  await field(page).fill('And then this');
  await button(page, 'Queue message').tap();
  await expect(page.getByRole('list', { name: 'Queued messages' })).toContainText('And then this');
  await expectRest(page);
  await expect(field(page)).not.toBeFocused();

  await field(page).tap();
  await field(page).fill('Use the other port');
  await page.locator('.steer-button').tap();
  await expect
    .poll(() => page.evaluate(() => (window as any).steeringSent?.[0]?.input.text))
    .toBe('Use the other port');
  await expectRest(page);
  await page.waitForTimeout(200);
  expect(await page.evaluate(() => (window as any).seen)).toEqual(['open', 'rest', 'open', 'rest']);

  // A draft left while the reply runs is queued from the resting line, where Stop was.
  const stop = await button(page, 'Stop response').boundingBox();
  await field(page).tap();
  await field(page).fill('And last');
  await answer(page).tap();
  await expectRest(page);
  expect(await button(page, 'Queue message').boundingBox()).toEqual(stop);
  await button(page, 'Queue message').tap();
  await expect(page.getByRole('list', { name: 'Queued messages' })).toContainText('And last');
  await expectRest(page);
});

test('a bar at rest opens the usage details above the line @webkit', async ({ page }) => {
  await openChat(page);
  const details = page.locator('#usage-details');
  const bar = page.getByRole('button', { name: /^Show 5-hour usage details/ });
  await bar.tap();
  await expect(details).toContainText('Codex usage');
  await expectRest(page);
  const panel = (await details.boundingBox())!;
  const composer = (await page.locator('.composer').boundingBox())!;
  expect(panel.y).toBeGreaterThan(0);
  expect(panel.y + panel.height).toBeLessThanOrEqual(composer.y);
  await page.screenshot({ path: 'artifacts/composer-rest-details.png' });
  await button(page, 'Close usage details').tap();
  await expect(details).toHaveCount(0);
  await expectRest(page);
  // Below the bars, the rest of the page's edge answers for them too.
  const box = (await bar.boundingBox())!;
  await page.touchscreen.tap(box.x + box.width / 2, 842);
  await expect(details).toBeVisible();
});

test('a phone opens a chat with its composer at rest @webkit', async ({ page }) => {
  await open(page);
  await field(page).tap();
  await send(page, 'First chat');
  await finish(page);
  await expectRest(page);

  // A new chat keeps its whole composer. Opened in its field, then left on one of its tools, it
  // stays open; a chat a notification opens, without a tap anywhere, still opens at rest.
  await page.getByRole('button', { name: 'Open conversations' }).tap();
  await page
    .getByRole('dialog', { name: 'Conversations' })
    .getByRole('button', { name: 'New conversation', exact: true })
    .tap();
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await field(page).tap();
  await button(page, 'Attach images').focus();
  const first = await page.evaluate(
    () =>
      JSON.parse(localStorage.getItem('test-workspace')!).conversations.find(
        (c: { title: string }) => c.title === 'First chat',
      ).id as string,
  );
  await page.evaluate(
    (id) => (window as any).emitTauriEvent('studio-notification-open', id),
    first,
  );
  await expect(page.locator('.message.user')).toContainText('First chat');
  await expectRest(page);
});

test('a wide window never rests the composer', async ({ page }) => {
  await page.setViewportSize({ width: 1380, height: 900 });
  await open(page);
  await field(page).fill('How do I run it?');
  await button(page, 'Send message').click();
  await page.waitForFunction(() => !!(window as any).emitCapability);
  await finish(page);
  await page.locator('.message.user').last().click();
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await expect(button(page, 'Attach images')).toBeVisible();
  expect(await lines(page)).toBeCloseTo(3, 1);
});
