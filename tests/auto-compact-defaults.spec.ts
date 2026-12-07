import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

// The auto-compaction size new Claude and Codex chats start with, set in Settings
// (src/lib/auto-compact-defaults.ts).
async function pick(page: Page, label: string, name: string) {
  await page.getByRole('combobox', { name: label, exact: true }).click();
  await page.getByRole('option', { name, exact: true }).click();
}
const savedDefaults = (page: Page) =>
  page.evaluate(
    () => JSON.parse(localStorage.getItem('test-workspace')!).autoCompactDefaults ?? null,
  );
const lastAgent = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request')!).agent);

const runCount = (page: Page) =>
  page.evaluate(() => ((window as any).runRequests ?? []).length as number);

async function reply(page: Page, text: string) {
  const runs = await runCount(page);
  await page.getByLabel('Message', { exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  // The mock replaces emitCapability as the run it belongs to starts.
  await expect.poll(() => runCount(page)).toBe(runs + 1);
  await page.evaluate(() => {
    (window as any).emitCapability({ kind: 'text', text: 'Done' });
    (window as any).finishCapabilities('complete');
  });
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
}
const newChat = (page: Page) =>
  page.getByRole('button', { name: 'New conversation', exact: true }).first().click();

test('new Claude and Codex chats start with the auto-compaction size Settings gives their agent', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  await pick(page, 'Agent', 'Claude');
  await reply(page, 'Before the default');
  expect((await lastAgent(page)).autoCompactTokens).toBeUndefined();
  const before = page.locator('.conversation-item', { hasText: 'Before the default' });
  await expect(before).toHaveCount(1);

  // A new chat opened before the default changes takes the new one, as long as it had the old.
  await newChat(page);
  await page.getByLabel('Message', { exact: true }).fill('After the default');
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  const section = page.getByRole('region', { name: 'Auto-compaction' });
  await expect(section.getByRole('combobox', { name: 'New Claude chats' })).toContainText(
    'Automatic',
  );
  await expect(section.getByRole('combobox', { name: 'New Codex chats' })).toContainText(
    'Automatic',
  );
  await pick(page, 'New Claude chats', '1,000,000 tokens');
  await expect.poll(() => savedDefaults(page)).toEqual({ claude: 1_000_000 });
  // Any other size, as in a chat's own usage panel.
  await pick(page, 'New Codex chats', 'Custom size…');
  await section.getByLabel('Codex auto-compaction tokens').fill('300000');
  await section.getByRole('button', { name: 'Apply', exact: true }).click();
  await expect.poll(() => savedDefaults(page)).toEqual({ claude: 1_000_000, codex: 300_000 });
  await expect(section.getByRole('combobox', { name: 'New Codex chats' })).toContainText(
    '300,000 tokens',
  );
  await section.screenshot({ path: 'artifacts/auto-compact-defaults/settings.png' });
  await page.setViewportSize({ width: 390, height: 844 });
  await section.scrollIntoViewIfNeeded();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await section.screenshot({ path: 'artifacts/auto-compact-defaults/settings-mobile.png' });
  await page.setViewportSize({ width: 1380, height: 900 });
  await settings.click();

  await expect(page.getByLabel('Message', { exact: true })).toHaveValue('After the default');
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  await expect(page.getByRole('combobox', { name: 'Claude auto-compaction window' })).toContainText(
    '1,000,000 tokens',
  );
  await page.getByRole('button', { name: 'Close usage details' }).click();
  await reply(page, 'After the default');
  expect((await lastAgent(page)).autoCompactTokens).toBe(1_000_000);

  // A chat that existed keeps its own size.
  await before.click();
  await reply(page, 'Still automatic');
  expect((await lastAgent(page)).provider).toBe('claude');
  expect((await lastAgent(page)).autoCompactTokens).toBeUndefined();

  // Codex chats start with theirs, and each chat can still change its own.
  await newChat(page);
  await pick(page, 'Agent', 'Codex');
  await reply(page, 'A Codex chat');
  expect((await lastAgent(page)).provider).toBe('codex');
  expect((await lastAgent(page)).autoCompactTokens).toBe(300_000);
  await page.getByRole('button', { name: /Show context usage details/ }).click();
  const limit = page.getByRole('combobox', { name: 'Codex auto-compaction limit' });
  await expect(limit).toContainText('300,000 tokens');
  await pick(page, 'Codex auto-compaction limit', 'Automatic');
  await page.getByRole('button', { name: 'Close usage details' }).click();
  await reply(page, 'Back to automatic');
  expect((await lastAgent(page)).autoCompactTokens).toBeUndefined();

  // Automatic again for new Claude chats.
  await settings.click();
  await pick(page, 'New Claude chats', 'Automatic');
  await expect.poll(() => savedDefaults(page)).toEqual({ codex: 300_000 });
});
