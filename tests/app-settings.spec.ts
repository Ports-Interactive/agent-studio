import { expect, test, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// A desktop whose app keeps this device's settings in app data (src-tauri/core/src/device_settings.rs,
// docs/RUST-MIGRATION.md, ticket 10): it hands them to its window's page in a script that runs before
// the page's own (src-tauri/src/page_settings.rs), as they were when the window was made, and keeps
// each change the page asks for. A fresh WebView2 profile then loses none of them, and the first
// page after the update copies over what an earlier release kept in WebView2's storage, once.

type Asked = { changes: Record<string, string | null>; copied: boolean };
/** The names the page asked the app to keep after the first `from` asks, copies apart. */
const changedSince = (asked: Asked[], from: number) =>
  asked.slice(from).flatMap((each) => (each.copied ? ['(a copy)'] : Object.keys(each.changes)));

/**
 * The app keeping `values`, or nothing yet (null), with `earlier` in WebView2's storage as an
 * earlier release left it. What the page asks the app to keep goes into the list returned.
 */
async function start(
  page: Page,
  values: Record<string, string> | null,
  earlier: Record<string, string> = {},
) {
  const asked: Asked[] = [];
  await page.exposeFunction('keepDeviceSettings', (args: Asked) => void asked.push(args));
  await mockDesktop(page, 'capabilities');
  await page.addInitScript(
    ({ values, earlier }) => {
      if (window.top !== window) return;
      const w = window as any;
      // Once, so that a reload keeps what the page did with it.
      if (!sessionStorage.getItem('earlier-given')) {
        sessionStorage.setItem('earlier-given', 'yes');
        for (const [name, value] of Object.entries(earlier)) localStorage.setItem(name, value);
      }
      // As the window was made: a reload hands over the same.
      Object.defineProperty(window, '__AGENT_STUDIO_SETTINGS__', {
        value: Object.freeze({ values: values && Object.freeze({ ...values }) }),
      });
      const internals = w.__TAURI_INTERNALS__;
      const invoke = internals.invoke.bind(internals);
      internals.invoke = (command: string, args: unknown, options: unknown) =>
        command === 'change_device_settings'
          ? w.keepDeviceSettings(args)
          : invoke(command, args, options);
    },
    { values, earlier },
  );
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Settings', exact: true })).toBeVisible({
    timeout: 20_000,
  });
  return asked;
}
const resizer = (page: Page) => page.getByRole('separator', { name: 'Resize sidebar' });
/** What a reload of the window takes up again: what its page holds, and what is yet to be kept. */
const reloadCopy = (page: Page) =>
  page.evaluate(() => JSON.parse(sessionStorage.getItem('agent-studio.device-settings') ?? 'null'));
/** Waits until the app has answered every change the page asked it to keep. */
const settled = (page: Page) =>
  expect.poll(async () => (await reloadCopy(page))?.changed).toEqual([]);
const earlierKept = (page: Page, name: string) =>
  page.evaluate((name) => localStorage.getItem(name), name);
async function chooseMode(page: Page, mode: 'Dark' | 'Light' | 'System') {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible();
  await page.getByRole('radio', { name: mode, exact: true }).click();
  await page.keyboard.press('Escape');
}

test('shows what the app keeps, whatever WebView2 kept, and asks it to keep each change', async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  const asked = await start(
    page,
    {
      'agent-studio.theme': 'light',
      'agent-studio.sidebar-width': '300',
      'agent-studio.model-lighting': 'flat',
    },
    { 'agent-studio.theme': 'dark', 'agent-studio.sidebar-width': '260' },
  );
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(resizer(page)).toHaveAttribute('aria-valuenow', '300');
  await chooseMode(page, 'System');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect
    .poll(() => asked.find((each) => each.changes['agent-studio.theme'] === 'system'))
    .toMatchObject({ copied: false });
  await resizer(page).focus();
  await page.keyboard.press('ArrowRight');
  await expect(resizer(page)).toHaveAttribute('aria-valuenow', '310');
  await expect
    .poll(() => asked.find((each) => each.changes['agent-studio.sidebar-width'] === '310'))
    .toMatchObject({ copied: false });
  // No copy of what WebView2 kept, which is left as it was.
  expect(asked.filter((each) => each.copied)).toEqual([]);
  expect(await earlierKept(page, 'agent-studio.theme')).toBe('dark');
  expect(await earlierKept(page, 'agent-studio.sidebar-width')).toBe('260');

  // A reload is handed over what was kept when the window was made, and shows what it changed.
  await settled(page);
  expect((await reloadCopy(page)).values).toMatchObject({
    'agent-studio.theme': 'system',
    'agent-studio.sidebar-width': '310',
  });
  const before = asked.length;
  await page.reload();
  await expect(resizer(page)).toHaveAttribute('aria-valuenow', '310');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  // What was kept is not sent again; the accounts' new readings may be.
  await page.waitForTimeout(1500);
  expect(changedSince(asked, before)).not.toContain('agent-studio.theme');
  expect(changedSince(asked, before)).not.toContain('agent-studio.sidebar-width');
  expect(changedSince(asked, before)).not.toContain('(a copy)');
});

test('the first page after the update copies over what WebView2 kept, once', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  const asked = await start(page, null, {
    'agent-studio.theme': 'light',
    'agent-studio.sidebar-width': '320',
    'agent-studio.model-lighting': 'flat',
    // No setting of this device.
    'agent-studio.opened-artifacts': '[]',
    'something-else': 'x',
  });
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect(resizer(page)).toHaveAttribute('aria-valuenow', '320');
  await expect.poll(() => asked.length).toBeGreaterThan(0);
  expect(asked[0]).toEqual({
    changes: {
      'agent-studio.theme': 'light',
      'agent-studio.sidebar-width': '320',
      'agent-studio.model-lighting': 'flat',
    },
    copied: true,
  });
  await chooseMode(page, 'Dark');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect
    .poll(() => asked.find((each) => each.changes['agent-studio.theme'] === 'dark'))
    .toMatchObject({ copied: false });
  expect(await earlierKept(page, 'agent-studio.theme')).toBe('light');

  // The window still hands over nothing, as when it was made: the reload copies nothing again.
  await settled(page);
  expect((await reloadCopy(page)).copy).toBeUndefined();
  const before = asked.length;
  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(resizer(page)).toHaveAttribute('aria-valuenow', '320');
  await page.waitForTimeout(1500);
  expect(changedSince(asked, before)).not.toContain('agent-studio.theme');
  expect(changedSince(asked, before)).not.toContain('agent-studio.sidebar-width');
  expect(asked.filter((each) => each.copied)).toHaveLength(1);
});
