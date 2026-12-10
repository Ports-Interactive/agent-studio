import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

// A Gemini chat over Antigravity's Agent Client Protocol (gemini_acp.rs) plans in its plan mode
// and takes steering while a reply runs, as Claude's and Codex's chats do.
async function geminiChat(page: Page) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  await page.getByRole('combobox', { name: 'Agent', exact: true }).click();
  await page
    .getByRole('option', { name: /^Gemini/ })
    .first()
    .click();
}

test('a Gemini chat offers Plan mode and sends it with its message', async ({ page }) => {
  await geminiChat(page);
  await page.getByRole('combobox', { name: 'Mode', exact: true }).click();
  await page.getByRole('option', { name: /^Plan/ }).click();
  await page.getByLabel('Message', { exact: true }).fill('Plan a small change');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.getByRole('combobox', { name: 'Mode', exact: true })).toBeDisabled();
  expect(
    await page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request')!).agent),
  ).toMatchObject({ provider: 'gemini', planMode: true });
});

test('a running Gemini reply takes a steer', async ({ page }) => {
  await geminiChat(page);
  const message = page.getByLabel('Message', { exact: true });
  await message.fill('Start working');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Stop response', exact: true })).toBeVisible();
  await message.fill('Also check the tests');
  await page.getByRole('button', { name: 'Steer', exact: true }).click();
  await expect(page.getByRole('group', { name: 'Steering message' })).toContainText(
    'Also check the tests',
  );
  expect(
    await page.evaluate(() =>
      (window as any).steeringSent.map((sent: { input: { text: string } }) => sent.input.text),
    ),
  ).toEqual(['Also check the tests']);
});
