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
// reopen the app, can you fix that?", and, asked whether its images should show on the other devices
// too, "Yes, I would like".
test('a draft has the same images on the phone and the desktop, through restarts and until it is sent @webkit', async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(120_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-drafts-image-'));
  const token = 'synthetic-drafts-image-relay-key';
  const relay = createRelay({ token, directory, webDirectory: resolve('build') });
  // While this is on, no upload of an image gets its answer. The relay itself holds them: WebKit's
  // service worker can bypass Playwright's routes.
  let holdUploads = true;
  const handle = relay.listeners('request')[0];
  relay.removeAllListeners('request');
  relay.on('request', (request, response) => {
    if (holdUploads && request.method === 'PUT' && request.url?.startsWith('/v1/images/')) return;
    handle.call(relay, request, response);
  });
  await new Promise<void>((done) => relay.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const ask = (method: string, path: string, body?: string | Uint8Array<ArrayBuffer>) =>
    fetch(`${url}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': desktopId,
        'x-studio-images': '1',
        'content-type': typeof body === 'string' ? 'application/json' : 'application/octet-stream',
      },
      body,
    });
  const call = async (method: string, path: string, body?: unknown) => {
    const response = await ask(method, path, body == null ? undefined : JSON.stringify(body));
    return { status: response.status, body: await response.json() };
  };
  const pixel =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';
  const picture = (name: string) => {
    const buffer = Buffer.concat([Buffer.from(pixel, 'base64'), Buffer.from(name)]);
    const hash = createHash('sha256').update(buffer).digest('hex');
    return { file: { name, mimeType: 'image/png', buffer }, hash };
  };
  const relayHolds = async (name: string) => {
    const asked = await call('POST', 'v1/images/missing', { hashes: [picture(name).hash] });
    return !asked.body.missing.length;
  };
  const phoneContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  try {
    await page.exposeFunction('relayBridge', (method: string, path: string, body?: unknown) =>
      call(method, path, body),
    );
    // This computer's app sends the images it holds, and reads those it does not from the relay.
    await page.exposeFunction('uploadImages', async (images: [string, string | undefined][]) => {
      const lacking: string[] = [];
      for (const [hash, data] of images)
        if (!data) lacking.push(hash);
        else await ask('PUT', `v1/images/${hash}`, new Uint8Array(Buffer.from(data, 'base64')));
      return lacking;
    });
    await page.exposeFunction('downloadImage', async (hash: string) =>
      Buffer.from(await (await ask('GET', `v1/images/${hash}`)).arrayBuffer()).toString('base64'),
    );
    // While this is off, the app has not reached the relay yet, as when it has just started.
    let reachable = true;
    await page.exposeFunction('relayReached', async () => {
      while (!reachable) await new Promise((done) => setTimeout(done, 50));
    });
    await page.route('**/relay-image/*', async (route) => {
      if (!reachable) return void (await route.fulfill({ status: 404, body: '' }));
      const response = await ask('GET', `v1/images/${route.request().url().split('/').at(-1)}`);
      const body = Buffer.from(await response.arrayBuffer());
      await route.fulfill({ status: response.status, contentType: 'image/png', body });
    });
    // Its reply runs until the test ends it, so that what the phone sends waits for it here.
    await mockDesktop(page, 'capabilities');
    await page.addInitScript((url) => {
      const w = window as any,
        native = w.__TAURI_INTERNALS__,
        { invoke, convertFileSrc } = native;
      const held = () => JSON.parse(localStorage.getItem('test-images') ?? '{}');
      let sync: unknown = null;
      native.convertFileSrc = (path: string, protocol?: string) =>
        protocol === 'studio-image' && !held()[path]
          ? `/relay-image/${path}`
          : convertFileSrc(path, protocol);
      native.invoke = async (command: string, args: any) => {
        args = w.studioCallArguments(command, args);
        if (command === 'relay_resume') {
          await w.relayReached();
          return url;
        }
        if (command === 'relay_request') return w.relayBridge(args.method, args.path, args.body);
        if (command === 'upload_chat_images')
          return w.uploadImages(args.hashes.map((hash: string) => [hash, held()[hash]?.data]));
        if (command === 'read_chat_image' && !held()[args.hash]) {
          const data = await w.downloadImage(args.hash);
          return Uint8Array.from(atob(data), (c) => c.charCodeAt(0)).buffer;
        }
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
    await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();

    const phone = await phoneContext.newPage();
    await phone.goto(url);
    await signInPwa(phone, token);
    const drawer = () =>
      phone.getByRole('button', { name: 'Open conversations', exact: true }).click();
    const openChat = async () => {
      await drawer();
      await phone.getByRole('button', { name: /^Build the importer(,|$)/ }).click();
    };
    const attach = (on: typeof page, name: string) =>
      on.getByLabel('Image files').setInputFiles(picture(name).file);
    const attached = (on: typeof page) => on.getByLabel('Attached images').getByRole('img');
    const shows = async (on: typeof page, ...names: string[]) => {
      await expect(attached(on)).toHaveCount(names.length, { timeout: 15_000 });
      for (const [index, name] of names.entries()) {
        await expect(attached(on).nth(index)).toHaveAttribute('alt', name);
        await expect(attached(on).nth(index)).toHaveJSProperty('naturalWidth', 1);
      }
    };
    const phoneKeeps = async () =>
      Object.keys(await viewerCache(phone)).filter((key) => key.includes(':draft-image:')).length;
    await openChat();
    const phoneInput = phone.getByLabel('Message', { exact: true });
    await attach(phone, 'photo.png');
    await phoneInput.fill('What is in this photo?');
    await shows(phone, 'photo.png');
    await expect.poll(phoneKeeps).toBe(1);
    // Its text goes ahead of the photo, which the desktop hears of once it can show it.
    await expect(input).toHaveValue('What is in this photo?', { timeout: 15_000 });
    await shows(page);
    expect(await relayHolds('photo.png')).toBe(false);

    // The phone's app closes before the photo went out, and sends it when it opens again.
    holdUploads = false;
    await phone.reload();
    await openChat();
    await expect(phoneInput).toHaveValue('What is in this photo?');
    await shows(phone, 'photo.png');
    await shows(page, 'photo.png');
    await page.screenshot({ path: testInfo.outputPath('desktop-draft-image.png') });

    // One attached on the desktop joins it, and what either writes leaves both, which go on
    // showing without being read again.
    const source = await attached(phone).first().getAttribute('src');
    expect(source).toMatch(/^blob:/);
    await attach(page, 'diagram.png');
    await input.fill('What is in this photo, and in the diagram?');
    await expect(phoneInput).toHaveValue('What is in this photo, and in the diagram?', {
      timeout: 15_000,
    });
    await shows(phone, 'photo.png', 'diagram.png');
    await expect(attached(phone).first()).toHaveAttribute('src', source!);
    await phone.screenshot({ path: testInfo.outputPath('phone-draft-images.png') });
    // Removed on one, it leaves the other, which goes on showing the rest after a restart.
    await phone.getByRole('button', { name: 'Remove photo.png' }).click();
    await shows(page, 'diagram.png');
    await phone.reload();
    await openChat();
    await shows(phone, 'diagram.png');

    // Sent from the phone, it leaves the desktop's composer, and the desktop sends it.
    await phone.getByRole('button', { name: 'Queue message' }).click();
    const queue = page.getByRole('list', { name: 'Queued messages' });
    await expect(queue.getByText('and in the diagram?')).toBeVisible({ timeout: 15_000 });
    await shows(page);
    await expect(input).toHaveValue('');
    await page.evaluate(() => {
      (window as any).emitCapability({ kind: 'text', text: 'Importer built.' });
      (window as any).finishCapabilities('complete');
    });
    const sentWith = (name: string) =>
      expect
        .poll(() =>
          page.evaluate(
            () => JSON.parse(localStorage.getItem('test-last-request')!).messages.at(-1).images,
          ),
        )
        .toEqual([
          {
            id: expect.any(String),
            name,
            mediaType: 'image/png',
            hash: picture(name).hash,
            bytes: picture(name).file.buffer.length,
          },
        ]);
    await sentWith('diagram.png');

    // A new chat of an image alone shows on the phone as one, and is discarded from there.
    await page.getByRole('button', { name: 'New conversation', exact: true }).click();
    await attach(page, 'idea.png');
    await drawer();
    const alone = phone.getByRole('button', { name: 'Unsent draft: Image conversation' });
    await expect(alone).toBeVisible({ timeout: 15_000 });
    await alone.click();
    await shows(phone, 'idea.png');
    await drawer();
    await phone.getByRole('button', { name: 'Discard draft: Image conversation' }).click();
    await shows(page);
    await expect(page.locator('.scratch-item')).toHaveCount(0);

    // A photo put in a new chat on the phone goes out from the desktop, which opens again before
    // it reaches the relay and shows the photo once it does. Discarding left the drawer open.
    await phone.getByRole('button', { name: 'New conversation', exact: true }).first().click();
    await attach(phone, 'receipt.png');
    await expect(page.locator('.scratch-item')).toHaveText(['Image conversation'], {
      timeout: 15_000,
    });
    await expect
      .poll(() => page.evaluate(() => localStorage.getItem('test-drafts')))
      .toContain('receipt.png');
    reachable = false;
    await page.reload();
    const missing = 'receipt.png is not available on this device';
    await expect(page.getByRole('img', { name: missing })).toBeVisible();
    reachable = true;
    await shows(page, 'receipt.png');
    await input.fill('Add this up');
    await page.getByRole('button', { name: 'Send message', exact: true }).click();
    await sentWith('receipt.png');
    await shows(page);
    await shows(phone);
    await drawer();
    await expect(phone.locator('.scratch-item')).toHaveCount(0, { timeout: 15_000 });
    // Nothing of them comes back, or is left on the phone once it starts again.
    await Promise.all([page.reload(), phone.reload()]);
    await expect(page.locator('.template-button')).toBeEnabled();
    await openChat();
    for (const own of [page, phone]) await shows(own);
    await expect(page.locator('.scratch-item')).toHaveCount(0);
    await expect.poll(phoneKeeps).toBe(0);
  } finally {
    await phoneContext.close();
    relay.closeAllConnections();
    await new Promise<void>((done) => relay.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});
