import { test, expect } from '@playwright/test';
import { createHash } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { signInPwa, viewerCache } from './pwa-helper';

// Unsent drafts show on every device of the workspace (requested 2026-12-10: "Can you show the
// drafts on the PWA/visualizer as well?"): a chat's unsent reply and a new chat not sent yet go
// through the relay's drafts store, never the workspace, and a draft cleared on one device is
// cleared on the others.

const desktopId = '11111111-1111-4111-8111-111111111111';

test('drafts written on the desktop show on the phone, and the phone’s on the desktop @webkit', async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(120_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-drafts-viewer-'));
  const token = 'synthetic-drafts-viewer-relay-key';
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
  // The texts of the drafts the relay holds, but for those cleared.
  const relayDrafts = async () =>
    ((await call('POST', 'v1/drafts/read', { since: 0 })).body.drafts as any[])
      .filter((d) => !d.cleared)
      .map((d) => d.text)
      .sort();
  const phoneContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  try {
    // While this is on, the desktop does not reach the drafts store, as with a dropped network.
    let unreachable = false;
    await page.exposeFunction('relayBridge', (method: string, path: string, body?: unknown) => {
      if (unreachable && path.startsWith('v1/drafts/')) throw new Error('Relay connection lost.');
      return call(method, path, body);
    });
    await mockDesktop(page);
    await page.addInitScript((url) => {
      const w = window as any,
        native = w.__TAURI_INTERNALS__,
        invoke = native.invoke;
      let sync: unknown = null;
      native.invoke = async (command: string, args: any) => {
        args = w.studioCallArguments(command, args);
        if (command === 'relay_resume') return url;
        if (command === 'relay_request') return w.relayBridge(args.method, args.path, args.body);
        if (command === 'load_sync_state') return sync;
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
    await expect(page.getByTestId('message').last()).toHaveAttribute('data-status', 'complete');

    // An unsent reply in that chat, and a new chat not sent yet.
    await input.fill('Unsent reply from the desktop');
    await page.getByRole('button', { name: 'New conversation', exact: true }).click();
    await input.fill('Plan the release');
    await expect(
      page.getByRole('button', { name: 'Unsent draft: Plan the release' }),
    ).toBeVisible();
    await expect
      .poll(relayDrafts, { timeout: 15_000 })
      .toEqual(['Plan the release', 'Unsent reply from the desktop']);
    // Drafts are never part of the workspace.
    const workspace = JSON.stringify((await call('GET', 'v1/state')).body);
    expect(workspace).toContain('Build the importer');
    expect(workspace).not.toContain('Unsent reply');
    expect(workspace).not.toContain('Plan the release');
    // The desktop goes back to the chat, where the phone's edits show as they come.
    await page.locator('.conversation-item').filter({ hasText: 'Build the importer' }).click();
    await expect(input).toHaveValue('Unsent reply from the desktop');

    // The phone shows both.
    const phone = await phoneContext.newPage();
    await phone.goto(url);
    await signInPwa(phone, token);
    const drawer = () =>
      phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
    await drawer();
    const phoneScratch = phone.getByRole('button', { name: 'Unsent draft: Plan the release' });
    await expect(phoneScratch).toBeVisible({ timeout: 15_000 });
    await phone.screenshot({ path: testInfo.outputPath('phone-drafts.png') });
    await phoneScratch.click();
    const phoneInput = phone.getByLabel('Message', { exact: true });
    await expect(phoneInput).toHaveValue('Plan the release');
    await drawer();
    await phone.getByRole('button', { name: /^Build the importer(,|$)/ }).click();
    await expect(phoneInput).toHaveValue('Unsent reply from the desktop');

    // What the phone writes shows in the desktop's composer.
    await phoneInput.fill('Edited on the phone');
    await expect(input).toHaveValue('Edited on the phone', { timeout: 15_000 });

    // A draft discarded on the desktop leaves the phone.
    await page.getByRole('button', { name: 'Unsent draft: Plan the release' }).hover();
    await page.getByRole('button', { name: 'Discard draft: Plan the release' }).click();
    await drawer();
    await expect(phoneScratch).toHaveCount(0, { timeout: 15_000 });

    // A new chat begun on the phone shows on the desktop.
    await phone.getByRole('button', { name: 'New conversation', exact: true }).first().click();
    await phoneInput.fill('Idea from the phone');
    await expect(
      page.getByRole('button', { name: 'Unsent draft: Idea from the phone' }),
    ).toBeVisible({ timeout: 15_000 });
    await page.screenshot({ path: testInfo.outputPath('desktop-drafts.png') });

    // The reply emptied on the phone empties the desktop's composer.
    await drawer();
    await phone.getByRole('button', { name: /^Build the importer(,|$)/ }).click();
    await expect(phoneInput).toHaveValue('Edited on the phone');
    await phoneInput.fill('');
    await expect(input).toHaveValue('', { timeout: 15_000 });
    await expect.poll(relayDrafts, { timeout: 15_000 }).toEqual(['Idea from the phone']);

    // Written on both before either heard of the other, neither is lost, on either device.
    unreachable = true;
    await input.fill('Written on the desktop');
    await phoneInput.fill('Written on the phone');
    await expect.poll(relayDrafts, { timeout: 15_000 }).toContain('Written on the phone');
    unreachable = false;
    const both = 'Written on the phone\n\nWritten on the desktop';
    await expect(input).toHaveValue(both, { timeout: 20_000 });
    await expect(phoneInput).toHaveValue(both, { timeout: 20_000 });
    await input.fill('');
    await expect(phoneInput).toHaveValue('', { timeout: 15_000 });
    await expect.poll(relayDrafts, { timeout: 15_000 }).toEqual(['Idea from the phone']);

    // A reload of the desktop keeps what it took, and takes nothing back.
    await page.reload();
    await expect(
      page.getByRole('button', { name: 'Unsent draft: Idea from the phone' }),
    ).toBeVisible({ timeout: 15_000 });
    await expect(page.getByRole('button', { name: 'Unsent draft: Plan the release' })).toHaveCount(
      0,
    );
    // A new session continues the draft written last, wherever it was written.
    await expect(input).toHaveValue('Idea from the phone');
    const saved = await page.evaluate(() => localStorage.getItem('test-drafts') ?? '');
    expect(saved).toContain('Idea from the phone');
    expect(saved).not.toContain('Edited on the phone');
    expect(saved).not.toContain('Plan the release');
    await expect.poll(relayDrafts, { timeout: 15_000 }).toEqual(['Idea from the phone']);
  } finally {
    await phoneContext.close();
    relay.closeAllConnections();
    await new Promise<void>((done) => relay.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

// Requested 2026-12-20: "I noticed that the draft doesn't keep the attached image when I close and
// reopen the app, can you fix that?" The phone has no image store of its own: its browser keeps
// the image beside its copy of the workspace until the message goes out.
test('an image attached on the phone stays with its draft there through a restart @webkit', async ({
  page,
  browser,
}) => {
  test.setTimeout(120_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-drafts-image-'));
  const token = 'synthetic-drafts-image-relay-key';
  const relay = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const call = async (method: string, path: string, body?: unknown) => {
    const response = await fetch(`${url}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': desktopId,
        'x-studio-images': '1',
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
    return { status: response.status, body: await response.json() };
  };
  const buffer = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
    'base64',
  );
  const hash = createHash('sha256').update(buffer).digest('hex');
  const relayHolds = async () =>
    !(await call('POST', 'v1/images/missing', { hashes: [hash] })).body.missing.length;
  const relayDrafts = async () =>
    (await call('POST', 'v1/drafts/read', { since: 0 })).body.drafts as any[];
  const phoneContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  try {
    await page.exposeFunction('relayBridge', (method: string, path: string, body?: unknown) =>
      call(method, path, body),
    );
    // Its reply runs until the test ends it, so that what the phone sends waits for it here.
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
        if (command === 'load_sync_state') return sync;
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
    await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();

    const phone = await phoneContext.newPage();
    await phone.goto(url);
    await signInPwa(phone, token);
    const openChat = async () => {
      await phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
      await phone.getByRole('button', { name: /^Build the importer(,|$)/ }).click();
    };
    await openChat();
    const phoneInput = phone.getByLabel('Message', { exact: true });
    const photo = phone.getByLabel('Attached images').getByRole('img', { name: 'photo.png' });
    const phoneKeeps = async () =>
      Object.keys(await viewerCache(phone)).filter((key) => key.includes(':draft-image:')).length;
    await phone
      .getByLabel('Image files')
      .setInputFiles({ name: 'photo.png', mimeType: 'image/png', buffer });
    await expect(photo).toHaveJSProperty('naturalWidth', 1);
    await expect.poll(phoneKeeps).toBe(1);
    // An image alone is no draft to the others, and with a text they show that.
    await expect.poll(relayDrafts, { timeout: 15_000 }).toEqual([
      { key: expect.any(String), updatedAt: expect.any(Number), cleared: true },
    ]);
    await phoneInput.fill('What is in this photo?');
    await expect(input).toHaveValue('What is in this photo?', { timeout: 15_000 });
    await expect(page.getByLabel('Attached images')).toHaveCount(0);
    expect(JSON.stringify(await relayDrafts())).not.toContain(hash);
    expect(await relayHolds()).toBe(false);

    // The phone's app closes and opens again.
    await phone.reload();
    await openChat();
    await expect(phoneInput).toHaveValue('What is in this photo?');
    await expect(photo).toHaveJSProperty('naturalWidth', 1);
    // What the desktop writes meanwhile joins it, and leaves the image.
    await input.fill('What is in this photo? In one line.');
    await expect(phoneInput).toHaveValue('What is in this photo? In one line.', {
      timeout: 15_000,
    });
    await expect(photo).toHaveJSProperty('naturalWidth', 1);

    // It goes out from there with its message, which the desktop sends.
    await phone.getByRole('button', { name: 'Queue message' }).click();
    const queue = page.getByRole('list', { name: 'Queued messages' });
    await expect(queue.getByText('What is in this photo? In one line.')).toBeVisible({
      timeout: 15_000,
    });
    expect(await relayHolds()).toBe(true);
    await expect(photo).toHaveCount(0);
    await page.evaluate(() => {
      (window as any).emitCapability({ kind: 'text', text: 'Importer built.' });
      (window as any).finishCapabilities('complete');
    });
    await expect
      .poll(() =>
        page.evaluate(
          () => JSON.parse(localStorage.getItem('test-last-request')!).messages.at(-1).images,
        ),
      )
      .toEqual([
        {
          id: expect.any(String),
          name: 'photo.png',
          mediaType: 'image/png',
          hash,
          bytes: buffer.length,
        },
      ]);
    // Nothing of it is left on the phone once it starts again.
    await phone.reload();
    await openChat();
    await expect(phoneInput).toHaveValue('');
    await expect(photo).toHaveCount(0);
    await expect.poll(phoneKeeps).toBe(0);
  } finally {
    await phoneContext.close();
    relay.closeAllConnections();
    await new Promise<void>((done) => relay.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});
