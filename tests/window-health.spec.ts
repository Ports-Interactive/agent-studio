import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// On 2026-12-09 the window's picture froze and took no input while its page, the app and two
// replies ran on; only Quit got out of it, and it stopped both replies. The window now tells the
// app with each check-in whether it drew, what input reached it and the chat it shows, and lets
// the app build it again with Reload window or Ctrl+R after saving what it holds
// (src-tauri/src/window_health.rs, src-tauri/src/window_recovery.rs).

const saved = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace') ?? 'null'));

async function startChat(page: Page, text: string) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await page.getByLabel('Message', { exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(async () => (await saved(page))?.conversations[0]?.id).toBeTruthy();
  return (await saved(page)).conversations[0].id as string;
}

test('check-ins tell the app the window draws, the input that reaches it and its chat', async ({
  page,
}) => {
  const chat = await startChat(page, 'Plan the week');
  await page.getByLabel('Message', { exact: true }).fill('A draft');
  // A check-in comes every 5 seconds, and judges the frame the one before asked for.
  await expect
    .poll(
      () =>
        page.evaluate(() =>
          ((window as any).heartbeats ?? []).some(
            (beat: any) => beat.visible && beat.health?.painted === true,
          ),
        ),
      { timeout: 20_000 },
    )
    .toBe(true);
  const beats = await page.evaluate(() => (window as any).heartbeats);
  expect(beats.at(-1)).toMatchObject({ visible: true, chat });
  expect(beats.some((beat: any) => beat.health.inputs > 0)).toBe(true);
  for (const beat of beats)
    expect(Object.keys(beat.health).sort()).toEqual(['busyMs', 'focused', 'inputs', 'painted']);
});

test('before the app builds the window again it saves the draft, and the new window opens its chat', async ({
  page,
}) => {
  const chat = await startChat(page, 'Plan the week');
  await page.getByLabel('Message', { exact: true }).fill('Words not sent yet');
  await page.evaluate(() => (window as any).emitTauriEvent('studio-reloading', null));
  await expect.poll(() => page.evaluate(() => (window as any).reloadsReady)).toEqual([{ chat }]);
  expect(await page.evaluate(() => localStorage.getItem('test-drafts') ?? '')).toContain(
    'Words not sent yet',
  );

  // The window built again: the same app session, which names the chat the old window showed.
  await page.evaluate((chat) => {
    const workspace = JSON.parse(localStorage.getItem('test-workspace')!);
    const session = workspace.appSessions.at(-1);
    localStorage.setItem(
      'test-app-session',
      JSON.stringify({
        id: session.id,
        startedAt: Date.parse(session.startedAt),
        reloaded: true,
        chat,
      }),
    );
  }, chat);
  await page.reload();
  await expect(page.locator('.message.user').first()).toContainText('Plan the week');
  await expect(page.getByLabel('Message', { exact: true })).toHaveValue('Words not sent yet');
  await expect(page.getByRole('tab', { name: /^Active/ })).toContainText('1');
});

test('a reloaded window whose chat is gone starts a new one', async ({ page }) => {
  await startChat(page, 'Plan the week');
  await page.evaluate(() => {
    const workspace = JSON.parse(localStorage.getItem('test-workspace')!);
    const session = workspace.appSessions.at(-1);
    localStorage.setItem(
      'test-app-session',
      JSON.stringify({
        id: session.id,
        startedAt: Date.parse(session.startedAt),
        reloaded: true,
        chat: '00000000-0000-4000-8000-000000000000',
      }),
    );
  });
  await page.reload();
  await expect(page.locator('.message')).toHaveCount(0);
  await expect(page.getByLabel('Message', { exact: true })).toBeVisible();
});
