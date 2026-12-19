// Run last, after the matched screenshots. The same active chat and artifact
// must survive every shortcut and viewport change.
import { expect } from '@playwright/test';

export async function documentKeys({
  page,
  title,
  chat,
  card,
  opened,
  controls,
  gpui,
  width,
  height,
}) {
  await page.keyboard.press('Enter');
  await expect(opened).toBeVisible();
  await expect(controls.close).toBeFocused();
  for (const key of ['Control+b', 'Control+,', 'Control+k', 'Control+n']) {
    await page.keyboard.press(key);
    // Use two real traversal steps as a dispatch barrier on GPUI.
    if (gpui) {
      await page.keyboard.press('Tab');
      await expect(controls.preview).toBeFocused();
      await page.keyboard.press('Shift+Tab');
      await expect
        .poll(() =>
          page.evaluate(() => {
            const s = window.studioFrame;
            return [s.page, s.drawer, s.messages, s.viewer.modal];
          }),
        )
        .toEqual(['Chats', false, 2, true]);
    }
    await expect(controls.close).toBeFocused();
  }

  await page.setViewportSize({ width: 1440, height: 850 });
  await expect.poll(async () => (await opened.boundingBox())?.width).toBeGreaterThan(900);
  await opened.getByRole('button', { name: 'Open in side panel', exact: true }).press('Enter');
  const dock = page.getByRole(gpui ? 'region' : 'dialog', { name: title, exact: true });
  const close = dock.getByRole('button', { name: 'Close artifact', exact: true });
  await expect(dock).toBeVisible();
  await expect(close).toBeFocused();
  await expect(dock.getByRole('button', { name: 'Open in modal', exact: true })).toBeVisible();
  await expect(card).toBeVisible();
  await card.focus();
  await expect(card).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(card).toBeFocused();
  await expect(close).toBeVisible();

  // A reader can return to the dock after visiting another focusable
  // item in the chat. Escape belongs to the reader's current location.
  const sidebar = gpui
    ? page.getByRole('button', { name: chat }).first()
    : page.locator('.conversation-item', { hasText: chat });
  await expect(sidebar).toBeVisible();
  await sidebar.focus();
  await page.keyboard.press('Escape');
  await expect(sidebar).toBeFocused();
  await expect(close).toBeVisible();
  await close.focus();
  await expect(close).toBeFocused();
  if (gpui) {
    await page.keyboard.press('Tab');
    await expect(dock.getByRole('tab', { name: 'Preview' })).toBeFocused();
    await page.keyboard.press('Shift+Tab');
    await expect(close).toBeFocused();
  }
  await page.keyboard.press('Escape');
  await expect(dock).toHaveCount(0);
  await expect(sidebar).toBeFocused();

  await card.press('Enter');
  await expect(controls.close).toBeFocused();
  await opened.getByRole('button', { name: 'Open in side panel', exact: true }).press('Enter');
  await expect(close).toBeFocused();
  await expect(dock.getByRole('button', { name: 'Open in modal', exact: true })).toBeVisible();
  await card.focus();
  await expect(card).toBeFocused();

  // A dock becoming a drawer takes focus back from its chat. Once
  // dismissed, it returns the reader to the same control in that chat.
  await page.setViewportSize({ width, height });
  await expect(opened).toBeVisible();
  await expect.poll(async () => (await opened.boundingBox())?.width).toBeLessThanOrEqual(width + 1);
  await expect(controls.close).toBeFocused();
  if (gpui) {
    await page.keyboard.press('Tab');
    await expect(controls.preview).toBeFocused();
  }
  await page.keyboard.press('Escape');
  await expect(opened).toHaveCount(0);
  await expect(card).toBeFocused();
}
