import { test, expect, type Page } from '@playwright/test';
import { called, desktop, loading, openChat, type Chat } from './app-helper';

// A desktop whose app tells the other devices that this computer is online and does what they ask
// of it (src-tauri/core/src/devices.rs, docs/RUST-MIGRATION.md, ticket 6): the window sends no
// heartbeat and takes no work, and follows the replies the app runs for a phone as it follows its
// own.
const row = (page: Page, title: string) =>
  page.locator('.conversation-item').filter({ has: page.getByText(title, { exact: true }) });
const stop = (page: Page) => page.getByRole('button', { name: 'Stop response' });
const started = (from: Chat) => ({
  ...from,
  id: 'a1000000-0000-4000-8000-000000000001',
  title: 'From the phone',
  messages: [],
});
/** The app does something, such as running a reply a phone asked for. */
const app = (page: Page, what: string, ...args: unknown[]): Promise<any> =>
  page.evaluate(({ what, args }) => (window as any).app[what](...args), { what, args });

/** The window is connected to the relay, which its app speaks to. */
async function connected(page: Page) {
  await expect
    .poll(async () => (await called(page, 'relay_devices')).length, loading)
    .toBeGreaterThan(0);
}

test('a chat started on a phone shows here as its reply goes on', async ({ page }) => {
  const workspace = await desktop(page, undefined, { paired: true });
  await page.goto('/');
  await connected(page);
  const run = await app(page, 'phoneSends', started(workspace.conversations[0]), 'Fix the login');
  await row(page, 'From the phone').click(loading);
  await expect(page.getByText('Fix the login', { exact: true })).toBeVisible();
  await app(page, 'reports', run, { kind: 'text', text: 'Looking at the login' });
  await expect(page.getByText('Looking at the login')).toBeVisible();
  await expect(stop(page)).toBeVisible();
  await app(page, 'ends', run);
  await expect(stop(page)).toHaveCount(0);
  // The window told the relay nothing and ran nothing for it.
  const asked = (await called(page, 'relay_request')).map((args) => args.path);
  expect(asked.filter((path) => /heartbeat|jobs/.test(path))).toEqual([]);
  expect(await called(page, 'run_agent')).toEqual([]);
});

test('a reply whose chat comes with a later sync is followed then', async ({ page }) => {
  const workspace = await desktop(page, undefined, { paired: true });
  await page.goto('/');
  await connected(page);
  const chat = started(workspace.conversations[0]);
  const run = await app(page, 'phoneSends', chat, 'Fix the login', true);
  await app(page, 'reports', run, { kind: 'text', text: 'Looking at the login' });
  await page.waitForTimeout(500);
  expect(await called(page, 'follow_run')).toEqual([]);
  await page.evaluate(() => (window as any).syncs());
  await row(page, 'From the phone').click(loading);
  await expect(page.getByText('Looking at the login')).toBeVisible();
  expect((await called(page, 'follow_run'))[0].runId).toBe(run);
  expect(await called(page, 'cancel_run')).toEqual([]);
});

test('Stop here ends a reply a phone asked for', async ({ page }) => {
  const workspace = await desktop(page, undefined, { paired: true });
  await page.goto('/');
  await connected(page);
  const chat = workspace.conversations[1];
  await openChat(page, chat);
  const run = await app(page, 'phoneSends', chat, 'Run the tests');
  await expect(page.getByText('Run the tests', { exact: true })).toBeVisible();
  await stop(page).click();
  await expect(stop(page)).toHaveCount(0);
  expect((await called(page, 'cancel_run')).map((args) => args.runId)).toContain(run);
});

test('a window that reloads follows a phone’s reply again and stops none whose chat is on its way', async ({
  page,
}) => {
  const workspace = await desktop(page, undefined, { paired: true });
  // Two replies run for a phone as the window starts over: one in a chat here, and one whose chat
  // the sync has yet to bring.
  await page.addInitScript(
    ({ here, coming }) => {
      const w = window as any;
      w.atStart = () => {
        w.atStart = undefined;
        w.here = w.app.phoneSends(here, 'Run the tests');
        w.coming = w.app.phoneSends(coming, 'Fix the login', true);
      };
    },
    { here: workspace.conversations[1], coming: started(workspace.conversations[0]) },
  );
  await page.goto('/');
  await connected(page);
  const run = (name: string) => page.evaluate((name) => (window as any)[name] as string, name);
  const followed = async () => (await called(page, 'follow_run')).map((args) => args.runId);
  await expect.poll(followed, loading).toContain(await run('here'));
  expect(await called(page, 'cancel_run')).toEqual([]);
  expect(await followed()).not.toContain(await run('coming'));
  await page.evaluate(() => (window as any).syncs());
  await expect.poll(followed, loading).toContain(await run('coming'));
  await expect(row(page, 'From the phone')).toBeVisible();
  expect(await called(page, 'cancel_run')).toEqual([]);
});
