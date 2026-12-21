import { test, expect, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { signInPwa } from './pwa-helper';

// A message queued behind a running reply is the workspace's, not the window's (requested
// 2026-12-06, after one queued from the phone showed nowhere else): every device lists a chat's
// queue, and the computer running the chat sends its next message when the reply ends, whichever
// device queued it. A message held after a stopped reply goes back to the device that wrote it.

const desktopId = '11111111-1111-4111-8111-111111111111';
const runCount = (page: Page) =>
  page.evaluate(() => Number(localStorage.getItem('test-run-count') ?? 0));
const lastUserText = (page: Page) =>
  page.evaluate(
    () =>
      JSON.parse(localStorage.getItem('test-last-request') ?? '{}').messages?.at(-1)?.text as
        string | undefined,
  );
const finishReply = (page: Page, text: string) =>
  page.evaluate((text) => {
    (window as any).emitCapability({ kind: 'text', text });
    (window as any).finishCapabilities('complete');
  }, text);

test('the phone and the desktop share a chat’s queue, and the desktop sends it', async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(120_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-queued-viewer-'));
  const token = 'synthetic-queued-messages-relay-key';
  const relay = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const call = async (method: string, path: string, body?: unknown) => {
    const response = await fetch(`${url}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': desktopId,
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
    return { status: response.status, body: await response.json() };
  };
  const relayQueue = async () =>
    ((await call('GET', 'v1/state')).body.workspace.queuedMessages ?? []).map(
      (m: { text: string; held?: true }) => `${m.text}${m.held ? ' (held)' : ''}`,
    );
  const phoneContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  try {
    // This computer runs the chat and syncs it through the relay.
    await page.exposeFunction('relayBridge', (method: string, path: string, body?: unknown) =>
      call(method, path, body),
    );
    await mockDesktop(page, 'capabilities');
    await page.addInitScript((url) => {
      const w = window as any,
        native = w.__TAURI_INTERNALS__,
        invoke = native.invoke;
      let sync: unknown = null;
      native.invoke = async (command: string, args: any) => {
        args = w.studioCallArguments(command, args);
        if (command === 'relay_resume') return url;
        if (command === 'relay_request') return w.relayBridge(args.method, args.path, args.body);
        if (command === 'open_sync_state') return { whole: sync };
        if (command === 'save_sync_state') {
          sync = w.studioCheckpoint(sync, args);
          return;
        }
        return invoke(command, args);
      };
    }, url);
    await page.goto('/');
    await chooseTestFolder(page);
    const input = page.getByLabel('Message', { exact: true });
    await input.fill('Build the importer');
    await page.getByRole('button', { name: 'Send message', exact: true }).click();
    const stop = page.getByRole('button', { name: 'Stop response' });
    await expect(stop).toBeVisible();
    await expect
      .poll(
        async () =>
          (await call('GET', 'v1/state')).body.workspace.conversations.some(
            (c: { messages: { status: string }[] }) => c.messages.at(-1)?.status === 'running',
          ),
        { timeout: 15_000 },
      )
      .toBe(true);

    // The phone opens the chat while its reply runs and queues a message behind it.
    const phone = await phoneContext.newPage();
    await phone.goto(url);
    await signInPwa(phone, token);
    // Its row says more than its title once the phone heard that its reply ended elsewhere.
    const openChat = async () => {
      await phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
      await phone.getByRole('button', { name: /^Build the importer(,|$)/ }).click();
    };
    await openChat();
    await expect(phone.getByRole('button', { name: 'Stop response' })).toBeVisible({
      timeout: 15_000,
    });
    const phoneInput = phone.getByLabel('Message', { exact: true });
    await phoneInput.fill('Then add tests');
    await phone.getByRole('button', { name: 'Queue message' }).click();
    const phoneQueue = phone.getByRole('list', { name: 'Queued messages' });
    await expect(phoneQueue.getByText('Then add tests')).toBeVisible();
    await expect(phoneQueue.getByText('After this reply')).toBeVisible();
    await expect(phoneInput).toHaveValue('');
    await phone.screenshot({ path: testInfo.outputPath('phone-queue.png') });

    // The desktop shows it, and sends it once the reply completes.
    const queue = page.getByRole('list', { name: 'Queued messages' });
    await expect(queue.getByText('Then add tests')).toBeVisible({ timeout: 15_000 });
    await expect(queue.getByText('After this reply')).toBeVisible();
    expect(await runCount(page)).toBe(1);
    await finishReply(page, 'Importer built.');
    await expect.poll(() => runCount(page)).toBe(2);
    expect(await lastUserText(page)).toBe('Then add tests');
    await expect(queue).toHaveCount(0);
    await expect.poll(relayQueue, { timeout: 15_000 }).toEqual([]);
    // The phone sees it sent, and sends nothing itself.
    await expect(phoneQueue).toHaveCount(0, { timeout: 15_000 });
    await expect(phone.locator('.message.user').getByText('Then add tests')).toBeVisible({
      timeout: 15_000,
    });

    // A message the desktop queues shows on the phone.
    await expect(stop).toBeVisible();
    await input.fill('And document it');
    await page.getByRole('button', { name: 'Queue message' }).click();
    await expect(queue.getByText('And document it')).toBeVisible();
    await expect(phoneQueue.getByText('And document it')).toBeVisible({ timeout: 15_000 });

    // The phone queues another one and leaves the chat; the desktop then stops the reply.
    await phoneInput.fill('One more from the phone');
    await phone.getByRole('button', { name: 'Queue message' }).click();
    await expect(phoneQueue.getByRole('listitem')).toHaveCount(2);
    await expect(queue.getByText('One more from the phone')).toBeVisible({ timeout: 15_000 });
    await phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
    await phone.getByRole('button', { name: 'New conversation', exact: true }).first().click();
    await stop.click();
    // Nothing goes after a stopped reply: the desktop's own message returns to its composer,
    // and the phone's waits for the phone, marked as not sent.
    await expect(input).toHaveValue('And document it');
    await expect(queue.getByRole('listitem')).toHaveCount(1);
    await expect(queue.getByText('One more from the phone')).toBeVisible();
    await expect(queue.getByText('Not sent')).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath('desktop-held.png') });
    await expect.poll(relayQueue, { timeout: 15_000 }).toEqual(['One more from the phone (held)']);

    // Back in the chat, the phone takes it back into its composer, and it leaves every list. What
    // returned to the desktop's is a draft, which both show (requested 2026-12-10).
    await openChat();
    await expect(phoneInput).toHaveValue(/One more from the phone/, { timeout: 15_000 });
    await expect(phoneInput).toHaveValue(/And document it/, { timeout: 15_000 });
    await expect(input).toHaveValue(await phoneInput.inputValue(), { timeout: 15_000 });
    await expect(phoneQueue).toHaveCount(0);
    await expect(queue).toHaveCount(0, { timeout: 15_000 });
    await expect.poll(relayQueue, { timeout: 15_000 }).toEqual([]);
    expect(await runCount(page)).toBe(2);
  } finally {
    await phoneContext.close();
    relay.closeAllConnections();
    await new Promise<void>((done) => relay.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});
