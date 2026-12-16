import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

const lastRequest = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request')!));

async function send(page: Page, text: string) {
  const messages = page.locator('.message');
  const before = await messages.count();
  await page.getByLabel('Message', { exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect(messages).toHaveCount(before + 2);
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
}

async function openSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  return page.getByRole('region', { name: 'Codex chat instructions', exact: true });
}

async function chooseAgent(page: Page, name: RegExp) {
  await page.getByRole('combobox', { name: 'Agent', exact: true }).click();
  await page.getByRole('option', { name }).first().click();
}

test('Codex chat instructions start empty, save, clear, and reach only Codex chats', async ({
  page,
}) => {
  await mockDesktop(page);
  await page.goto('/');
  await chooseTestFolder(page);
  await chooseAgent(page, /^Codex/);
  await send(page, 'Codex reply');
  expect(await lastRequest(page)).not.toHaveProperty('codexInstructions');

  let section = await openSettings(page);
  const field = section.getByLabel('Codex chat instructions', { exact: true });
  const save = section.getByRole('button', { name: 'Save Codex instructions', exact: true });
  const clear = section.getByRole('button', { name: 'Clear', exact: true });
  await expect(field).toHaveValue('');
  await expect(section.getByText(/^Off: Codex chats get no added instructions/)).toBeVisible();
  await expect(save).toBeDisabled();
  await expect(clear).toBeDisabled();
  await field.fill('Run tests to the end before you answer.');
  await expect(section.getByText(/Custom instructions · .* Unsaved changes/)).toBeVisible();
  await save.click();
  await expect(section.getByRole('status')).toHaveText('Saved for the next Codex reply.');
  await expect(save).toBeDisabled();

  await page.reload();
  section = await openSettings(page);
  await expect(field).toHaveValue('Run tests to the end before you answer.');
  await section.screenshot({ path: 'artifacts/codex-instructions/settings.png' });
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await send(page, 'Instructed reply');
  expect((await lastRequest(page)).codexInstructions).toBe(
    'Run tests to the end before you answer.',
  );
  // Conversation instructions, and Claude's own setting, stay apart.
  expect((await lastRequest(page)).agent.instructions).toBe('');
  expect(await lastRequest(page)).not.toHaveProperty('claudeInstructions');

  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await chooseTestFolder(page);
  await chooseAgent(page, /^Claude/);
  await send(page, 'Claude reply');
  expect(await lastRequest(page)).not.toHaveProperty('codexInstructions');

  section = await openSettings(page);
  await clear.click();
  await expect(section.getByRole('status')).toHaveText('Codex chats get no added instructions.');
  await expect(field).toHaveValue('');
  await expect(clear).toBeDisabled();
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await chooseTestFolder(page);
  await chooseAgent(page, /^Codex/);
  await send(page, 'Plain reply');
  expect(await lastRequest(page)).not.toHaveProperty('codexInstructions');
});
