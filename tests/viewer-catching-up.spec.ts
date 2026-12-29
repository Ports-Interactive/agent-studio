import { signInPwa, viewerCache } from './pwa-helper';
import { test, expect } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { emptyShared } from '../src/lib/sync';

// A phone that was away while much changed reads that a part at a time. The relay refuses what a
// device sends once another wrote since it looked, and a computer with replies running writes every
// few seconds, so what the phone's user did waited until every part had come (2026-12-28). It goes
// again at once, after the part under way (`resends` in src/lib/transport.ts).
const token = 'synthetic-viewer-catching-up-relay-key';
const count = 130;
const chatId = (n: number) => `88888888-8888-4888-8888-${n.toString(16).padStart(12, '0')}`;
test.use({ serviceWorkers: 'block' });

test('a phone that was away sends what its user does before it has all that changed', async ({
  page,
}) => {
  const directory = mkdtempSync(join(tmpdir(), 'agent-studio-viewer-catching-up-'));
  // Some 30 chats an answer.
  const relay = createRelay({
    token,
    directory,
    webDirectory: resolve('build'),
    limits: { answer: 60_000 },
  });
  await new Promise<void>((resolve) => relay.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${(relay.address() as { port: number }).port}`;
  const computer = crypto.randomUUID();
  const request = async (method: string, path: string, body?: unknown) => {
    const response = await fetch(`${origin}/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': computer,
        'content-type': 'application/json',
      },
      body: body == null ? undefined : JSON.stringify(body),
    });
    expect(response.status, path).toBe(200);
    return (await response.json()) as any;
  };
  const onRelay = async (n: number) =>
    (await request('POST', 'v1/state/chats', { ids: [chatId(n)] })).chats[0];
  const at = new Date(Date.now() - 3_600_000).toISOString();
  /** The computer writes a chat, each of which is then newer than the ones before. */
  const writes = async (n: number, title: string, meta?: unknown) => {
    const chat = {
      id: chatId(n),
      title,
      titleStatus: 'generated',
      settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
      createdAt: at,
      updatedAt: at,
      messages: [
        {
          id: chatId(1000 + n),
          role: 'user',
          blocks: [{ type: 'markdown', text: `Question ${n}. ${'Background. '.repeat(100)}` }],
          status: 'complete',
          createdAt: at,
        },
      ],
    };
    const { revision } = await request('GET', 'v1/state/revision');
    await request('POST', 'v1/state/patch', {
      revision,
      upsert: [chat],
      ...(meta ? { meta } : {}),
    });
  };
  const row = (title: string) =>
    page.locator('.conversation-item').filter({ hasText: new RegExp(`${title}$`) });
  try {
    const { conversations: _none, ...meta } = emptyShared();
    for (let n = 0; n < count; n++) await writes(n, `Chat ${n}`, n ? undefined : meta);
    await page.goto(origin);
    await signInPwa(page, token);
    await expect(row(`Chat ${count - 1}`)).toBeVisible();
    const synced = async () =>
      Object.keys(await viewerCache(page)).some((k) => k.endsWith(':sync'));
    await expect.poll(synced).toBe(true);
    // Everything changes while it is away.
    await page.goto('about:blank');
    for (let n = 0; n < count; n++) await writes(n, `Later ${n}`);
    // Each answer with chats waits for the test, and the computer writes while it is on its way.
    const waiting: (() => void)[] = [];
    let answered = 0;
    await page.route('**/v1/state/chats', async (route) => {
      await new Promise<void>((resolve) => waiting.push(resolve));
      await writes(0, `Step ${++answered}`);
      await route.continue();
    });
    const arrives = () => expect.poll(() => waiting.length).toBe(1);
    await page.goto(origin);
    await arrives();
    waiting.shift()!();
    await expect(row(`Later ${count - 1}`)).toBeVisible();
    // Its user moves that chat to History while the second part is on its way.
    await arrives();
    await row(`Later ${count - 1}`).hover();
    const move = { name: `Move Later ${count - 1} to history`, exact: true };
    await page.getByRole('button', move).click();
    await expect(page.getByRole('tab', { name: 'History 1', exact: true })).toBeVisible();
    expect((await onRelay(count - 1)).archived).toBeFalsy();
    waiting.shift()!();
    await arrives();
    waiting.shift()!();
    // It goes with the third, though the computer wrote meanwhile, as the fourth waits.
    await arrives();
    expect(answered).toBe(3);
    expect((await onRelay(count - 1)).archived).toBe(true);
    await expect(row('Chat 5')).toBeVisible();
    // Then the rest comes, and none is lost or doubled on either side.
    const rest = setInterval(() => waiting.shift()?.(), 20);
    await expect(row('Later 1')).toBeVisible({ timeout: 20_000 });
    clearInterval(rest);
    waiting.shift()?.();
    await expect(page.getByRole('tab', { name: `Active ${count - 1}`, exact: true })).toBeVisible();
    await expect(page.getByRole('tab', { name: 'History 1', exact: true })).toBeVisible();
    const { chats } = await request('GET', 'v1/state/manifest');
    expect(Object.keys(chats)).toHaveLength(count);
  } finally {
    relay.closeAllConnections();
    await new Promise<void>((resolve) => relay.close(() => resolve()));
    rmSync(directory, { recursive: true, force: true });
  }
});
