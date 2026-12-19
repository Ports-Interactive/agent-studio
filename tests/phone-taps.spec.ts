import { expect, test, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { initialWorkspace, type Conversation } from '../src/lib/domain';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { seedAndPairPwa } from './pwa-helper';
import { reasoningPicker, reasoningSlider } from './reasoning-helper';

/**
 * A tap chooses from the app's lists and leaves focus where it was (reported 2026-12-19: "I
 * couldn't select any value from the dropdown on the PWA, so I can't select the project, account
 * and PC on the mobile"). iOS 27 sends a tap's mouse events although the page cancelled its
 * `pointerdown` (WebKit bug 329600), and its `mousedown` took focus from a list, which closed
 * before the click. Taps here come that way in both engines. See `src/lib/keep-focus.ts`.
 */
test.use({ viewport: { width: 430, height: 932 }, isMobile: true, hasTouch: true });
test.beforeEach(({ page }) =>
  page.addInitScript(() => {
    const cancel = PointerEvent.prototype.preventDefault;
    PointerEvent.prototype.preventDefault = function (this: PointerEvent) {
      // Cancelled as far as the page can tell, while the browser goes on with the tap.
      if (this.type === 'pointerdown' && this.pointerType === 'touch')
        Object.defineProperty(this, 'defaultPrevented', { value: true });
      else cancel.call(this);
    };
  }),
);

const picker = (page: Page, name: string) => page.getByRole('combobox', { name, exact: true });
const list = (page: Page) => page.getByRole('listbox');

async function choose(page: Page, from: string, name: string) {
  await picker(page, from).tap();
  await page.getByRole('option', { name, exact: true }).tap();
  await expect(picker(page, from)).toContainText(name);
  await expect(list(page)).toHaveCount(0);
}
/** A new Claude chat in a folder, set up with the mouse. */
async function claude(page: Page) {
  await mockDesktop(page);
  await page.goto('/');
  await chooseTestFolder(page);
  for (const [from, name] of [
    ['Agent', 'Claude'],
    ['Model', 'Opus'],
  ]) {
    await picker(page, from).click();
    await page.getByRole('option', { name, exact: true }).click();
  }
  await expect(reasoningPicker(page)).toHaveText('Medium');
}

test('the Viewer’s computer, folder and account are chosen with a tap @webkit', async ({
  page,
}, testInfo) => {
  const directory = mkdtempSync(join(tmpdir(), 'studio-phone-taps-'));
  const token = 'synthetic-phone-taps-workspace-key';
  const relay = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;

  // Two computers with two accounts each, and a chat in a folder of the first.
  const workspace = initialWorkspace();
  const { computers, environments, accounts, connections } = workspace.fleet;
  for (const name of ['Desk', 'Laptop']) {
    const computerId = crypto.randomUUID();
    computers.push({ id: computerId, name });
    environments.push({
      id: crypto.randomUUID(),
      computerId,
      name: 'Windows',
      platform: 'windows',
    });
  }
  for (const name of ['Personal', 'Work']) {
    const accountId = crypto.randomUUID();
    accounts.push({ id: accountId, name, provider: 'claude', purpose: 'personal' });
    for (const { id: environmentId } of environments)
      connections.push({ id: crypto.randomUUID(), accountId, environmentId, profile: 'existing' });
  }
  const [{ id: host, computerId }] = environments;
  const createdAt = new Date().toISOString();
  const chat: Conversation = {
    id: crypto.randomUUID(),
    title: 'Build the importer',
    createdAt,
    updatedAt: createdAt,
    archived: false,
    location: { computerId, environmentId: host, path: 'C:\\Projects\\importer' },
    settings: {
      provider: 'claude',
      connectionId: connections[0].id,
      model: '',
      reasoning: '',
      instructions: '',
    },
    messages: [],
  };
  workspace.conversations.push(chat);

  // The first computer is connected and answers for its folders.
  const call = async (method: string, path: string, body?: unknown) => {
    const response = await fetch(`${url}/v1/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': host,
        'content-type': 'application/json',
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) throw new Error(`Fixture relay ${path}: ${response.status}`);
    return response.json();
  };
  let connected = true;
  const computer = async () => {
    while (connected) {
      await call('POST', 'heartbeat', {
        environmentId: host,
        connections: connections
          .filter((connection) => connection.environmentId === host)
          .map(({ id }) => ({
            connectionId: id,
            installed: true,
            auth: 'ready',
            detail: 'Synthetic executor',
            version: 'test',
          })),
        running: [],
      });
      for (const job of await call('GET', 'jobs'))
        await call(
          'PUT',
          `jobs/${job.id}`,
          job.method === 'folders'
            ? {
                status: 'complete',
                events: [],
                result: { path: job.args.path, parent: 'C:\\', entries: [], truncated: false },
              }
            : { status: 'error', events: [], error: 'The fixture answers for folders only.' },
        );
      await new Promise((done) => setTimeout(done, 100));
    }
  };
  let working: Promise<void> | undefined;
  try {
    await seedAndPairPwa(page, url, token, workspace);
    working = computer();
    await expect(picker(page, 'Computer')).toHaveText('Desk');
    await choose(page, 'Computer', 'Laptop');
    await choose(page, 'Computer', 'Desk');
    await choose(page, 'Folder', 'importer');
    await choose(page, 'Agent', 'Claude · Work');
    await page.screenshot({ path: testInfo.outputPath('chosen.png') });
  } finally {
    connected = false;
    await working;
    relay.closeAllConnections();
    await new Promise<void>((done) => relay.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

test('an open list or slider keeps taking taps until its own button closes it @webkit', async ({
  page,
}) => {
  await claude(page);
  await picker(page, 'Model').tap();
  await expect(list(page)).toBeVisible();
  await picker(page, 'Model').tap();
  await expect(list(page)).toHaveCount(0);
  await choose(page, 'Model', 'CLI default');
  await choose(page, 'Model', 'Opus');

  // Each tap on the slider is a step, as each arrow key is.
  await reasoningPicker(page).tap();
  for (const level of ['High', 'Low']) {
    await page.locator('.slider-names').getByText(level, { exact: true }).tap();
    await expect(reasoningPicker(page)).toHaveText(level);
    await expect(reasoningSlider(page)).toBeFocused();
  }
  await reasoningPicker(page).tap();
  await expect(reasoningSlider(page)).toHaveCount(0);
});

test('a tap on a command leaves the message its keyboard @webkit', async ({ page }) => {
  await claude(page);
  const message = page.getByLabel('Message', { exact: true });
  await message.tap();
  await message.pressSequentially('/usa');
  await page.getByRole('option', { name: '/usage', exact: true }).tap();
  await expect(
    page.getByRole('button', { name: 'Close usage details', exact: true }),
  ).toBeVisible();
  await expect(message).toHaveValue('');
  await expect(message).toBeFocused();
});

test('the page holds up no touch @webkit', async ({ page }) => {
  // A `touchend` listener that could cancel the touch is what sets off iOS 27's mistake, as its
  // reports have it, and makes every tap wait for the page.
  await page.addInitScript(() => {
    const passive: Record<string, boolean> = ((window as any).touchListeners = {});
    const listen = EventTarget.prototype.addEventListener;
    EventTarget.prototype.addEventListener = function (type, listener, options) {
      if (type.startsWith('touch'))
        passive[type] =
          passive[type] !== false && typeof options === 'object' && options.passive === true;
      listen.call(this, type, listener, options);
    };
  });
  await mockDesktop(page);
  await page.goto('/');
  await page.getByLabel('Message', { exact: true }).waitFor();
  expect(await page.evaluate(() => (window as any).touchListeners)).toEqual({
    touchstart: true,
    touchend: true,
    touchcancel: true,
  });
});

test('a color’s own button closes its picker @webkit', async ({ page }) => {
  await mockDesktop(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Open conversations' }).tap();
  await page.getByRole('button', { name: 'Settings', exact: true }).tap();
  const accent = page.getByRole('button', { name: /^Accent, #/ });
  const colors = page.getByRole('dialog', { name: 'Accent', exact: true });
  await accent.tap();
  await expect(colors).toBeVisible();
  await accent.tap();
  await expect(colors).toHaveCount(0);
});
