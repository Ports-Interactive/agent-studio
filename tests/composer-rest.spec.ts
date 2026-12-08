import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

/**
 * On a phone, an open chat's composer rests as one line without its tools, model or usage bars
 * while nobody writes in it, and opens again when its field is used (requested 2026-12-08).
 */
test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

const field = (page: Page) => page.getByLabel('Message', { exact: true });
const lines = (page: Page) =>
  field(page).evaluate(
    (input) => (input.clientHeight - 2) / parseFloat(getComputedStyle(input).lineHeight),
  );
const area = (page: Page) => page.locator('.composer-area');

async function expectRest(page: Page) {
  await expect(area(page)).toHaveClass(/\bat-rest\b/);
  await expect.poll(() => lines(page)).toBeCloseTo(1, 1);
  await expect(page.getByRole('button', { name: 'Attach images' })).toBeHidden();
  await expect(page.locator('.usage-panel')).toBeHidden();
}
async function expectOpen(page: Page) {
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await expect.poll(() => lines(page)).toBeCloseTo(3, 1);
  await expect(page.getByRole('button', { name: 'Attach images' })).toBeVisible();
  await expect(page.locator('.usage-panel')).toBeVisible();
}

test('a phone rests an open chat’s composer until it is used', async ({ page }) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  // A new chat keeps its whole composer, whose tools set it up.
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await expect(page.getByRole('button', { name: 'Attach images' })).toBeVisible();

  await field(page).tap();
  await field(page).fill('How do I run it?');
  await page.getByRole('button', { name: 'Send message' }).tap();
  await page.waitForFunction(() => !!(window as any).emitCapability);
  // Sent with the button, it rests at once; Stop stays beside the line while the reply runs.
  await expect(area(page)).toHaveClass(/\bat-rest\b/);
  await expect.poll(() => lines(page)).toBeCloseTo(1, 1);
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Attach images' })).toBeHidden();
  await expect(page.locator('.usage-panel')).toBeHidden();
  const [line, stop] = await Promise.all([
    field(page).boundingBox(),
    page.getByRole('button', { name: 'Stop response' }).boundingBox(),
  ]);
  expect(Math.abs(line!.y + line!.height / 2 - (stop!.y + stop!.height / 2))).toBeLessThan(4);
  await page.screenshot({ path: 'artifacts/composer-rest-running.png' });

  await page.evaluate(() => {
    (window as any).emitCapability({ kind: 'text', text: 'Run `npm run dev`.' });
    (window as any).finishCapabilities('complete');
  });
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  await expectRest(page);
  await expect(page.locator('.composer-bottom')).toBeHidden();
  const restHeight = (await page.locator('.composer').boundingBox())!.height;
  expect(restHeight).toBeLessThan(60);
  await page.screenshot({ path: 'artifacts/composer-rest-idle.png' });

  // Its field opens it, with the keyboard, and a tap on the conversation rests it again.
  await field(page).tap();
  await expectOpen(page);
  await page.screenshot({ path: 'artifacts/composer-rest-open.png' });
  await page.locator('.message:not(.user) .prose').last().tap();
  await expectRest(page);

  // A draft left in it shows its first line at rest and keeps every line.
  await field(page).tap();
  await field(page).fill('First line\nSecond line\nThird line');
  await page.locator('.message:not(.user) .prose').last().tap();
  await expectRest(page);
  await expect(field(page)).toHaveValue('First line\nSecond line\nThird line');

  // A dialog the composer opens leaves it open beneath, and gives focus back to it on closing.
  await field(page).tap();
  await page.getByRole('button', { name: 'Templates', exact: true }).tap();
  await expect(page.getByRole('heading', { name: 'Input templates', exact: true })).toBeVisible();
  await page.getByRole('dialog').getByRole('heading', { name: 'Input templates' }).tap();
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('heading', { name: 'Input templates', exact: true })).toBeHidden();
  await expectOpen(page);

  // Choosing in one of its lists keeps it open, though the option closed its list as it was chosen.
  await page.getByRole('combobox', { name: 'Model', exact: true }).tap();
  await page.getByRole('option', { name: 'CLI default', exact: true }).tap();
  await expectOpen(page);

  // Stop, tapped beside the resting line, stops the reply: the composer stays where it is.
  await field(page).fill('Keep going');
  await page.getByRole('button', { name: 'Send message' }).tap();
  const stopButton = page.getByRole('button', { name: 'Stop response' });
  await expect(stopButton).toBeEnabled();
  await expect(area(page)).toHaveClass(/\bat-rest\b/);
  await stopButton.tap();
  await expect
    .poll(() => page.evaluate(() => (window as any).cancelCalls?.length ?? 0))
    .toBe(1);
  await expect(area(page)).toHaveClass(/\bat-rest\b/);
});

test('a phone opens a chat with its composer at rest', async ({ page }) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  await field(page).tap();
  await field(page).fill('First chat');
  await page.getByRole('button', { name: 'Send message' }).tap();
  await page.waitForFunction(() => !!(window as any).emitCapability);
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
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
  await page.getByRole('button', { name: 'Attach images' }).focus();
  const first = await page.evaluate(
    () =>
      JSON.parse(localStorage.getItem('test-workspace')!).conversations.find(
        (c: { title: string }) => c.title === 'First chat',
      ).id as string,
  );
  await page.evaluate((id) => (window as any).emitTauriEvent('studio-notification-open', id), first);
  await expect(page.locator('.message.user')).toContainText('First chat');
  await expectRest(page);
});

test('a wide window never rests the composer', async ({ page }) => {
  await page.setViewportSize({ width: 1380, height: 900 });
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  await field(page).fill('How do I run it?');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.waitForFunction(() => !!(window as any).emitCapability);
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  await page.locator('.message.user').last().click();
  await expect(area(page)).not.toHaveClass(/\bat-rest\b/);
  await expect(page.getByRole('button', { name: 'Attach images' })).toBeVisible();
  expect(await lines(page)).toBeCloseTo(3, 1);
});
