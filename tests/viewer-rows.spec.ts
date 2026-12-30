import { test, expect } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { emptyShared } from '../src/lib/sync';
import type { Conversation, Message } from '../src/lib/domain';
import { signInPwa } from './pwa-helper';
import { asks, atWork, done, read, stands } from './row-helper';

// On a phone the list says whose turn it is as the desktop's does (src/lib/row-stand.ts): of chats
// another computer runs, as the relay tells of them.
function workspace() {
  const shared = emptyShared();
  const [computer, environment, account, connection] = Array.from({ length: 4 }, () =>
    crypto.randomUUID(),
  );
  shared.fleet.computers.push({ id: computer, name: 'Studio PC' });
  shared.fleet.environments.push({
    id: environment,
    computerId: computer,
    name: 'Windows',
    platform: 'windows',
  });
  shared.fleet.accounts.push({
    id: account,
    name: 'Work Claude',
    provider: 'claude',
    purpose: 'personal',
  });
  shared.fleet.connections.push({
    id: connection,
    environmentId: environment,
    accountId: account,
    profile: 'isolated',
  });
  const settings = {
    connectionId: connection,
    provider: 'claude' as const,
    model: 'opus',
    reasoning: 'max' as const,
    instructions: '',
  };
  const at = new Date().toISOString();
  const chat = (
    title: string,
    reply: Partial<Message>,
    more: Partial<Conversation> = {},
  ): Conversation => ({
    id: crypto.randomUUID(),
    title,
    titleStatus: 'generated',
    settings,
    location: { computerId: computer, environmentId: environment, path: 'D:\\Projects\\Map' },
    createdAt: at,
    updatedAt: at,
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt: at,
        blocks: [{ type: 'markdown', text: title }],
      },
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        status: 'complete',
        createdAt: at,
        runId: crypto.randomUUID(),
        settings,
        blocks: [{ type: 'markdown', text: 'Here it is.' }],
        ...reply,
      },
    ],
    ...more,
  });
  const running = { status: 'running' as const, blocks: [] };
  shared.conversations.push(
    chat('Widen the map', running),
    chat('Which map', {
      ...running,
      questions: [
        {
          id: crypto.randomUUID(),
          revision: 1,
          status: 'pending',
          questions: [
            { id: 'map', header: 'Map', question: 'Which?', multiSelect: false, options: [] },
          ],
        },
      ],
    }),
    chat('Draw the coast', {}),
    chat('Name the bays', {}, { archived: true }),
  );
  return shared;
}

test('the list on a phone tells what works, what ended and what was read @webkit', async ({
  page,
}) => {
  test.setTimeout(90_000);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const directory = mkdtempSync(join(tmpdir(), 'studio-rows-'));
  const token = 'synthetic-viewer-rows-of-chats-owner-key';
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const state = async (body?: unknown) => {
    const response = await fetch(`${url}/v1/state`, {
      method: body === undefined ? 'GET' : 'PUT',
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': crypto.randomUUID(),
        'content-type': 'application/json',
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    expect(response.status).toBe(200);
    return (await response.json()) as {
      revision: number;
      workspace: ReturnType<typeof workspace>;
    };
  };
  const row = (title: string) => page.locator('.conversation-item').filter({ hasText: title });
  const list = page.getByRole('button', { name: 'Open conversations', exact: true });
  try {
    await state({ revision: 0, workspace: workspace() });
    await page.goto(url);
    await signInPwa(page, token);
    if (await list.isVisible()) await list.click();
    await expect(row('Draw the coast')).toBeVisible();
    await expect.poll(() => stands(row('Widen the map'))).toEqual(atWork);
    await expect.poll(() => stands(row('Which map'))).toEqual(asks);
    await expect.poll(() => stands(row('Draw the coast'))).toEqual(read);
    // Its light reaches the edge of the list, beneath the names, and widens nothing.
    const light = await row('Which map').evaluate((row) => {
      const [own, list] = [
        row.parentElement!.querySelector('.row-light')!,
        row.closest('.conversation-list')!,
      ];
      const [box, all] = [own.getBoundingClientRect(), list.getBoundingClientRect()];
      return {
        atEdge: Math.abs(box.right - all.right) < 1,
        fits: list.scrollWidth <= list.clientWidth,
        // One that goes further than that is cut there, and a finger takes nothing aside.
        aside: getComputedStyle(list).overflowX,
      };
    });
    expect(light).toEqual({ atEdge: true, fits: true, aside: 'hidden' });

    // The computer that runs it ends it while the phone shows the list.
    const { revision, workspace: shared } = await state();
    const chat = shared.conversations.find((c) => c.title === 'Widen the map')!;
    const ended = new Date().toISOString();
    Object.assign(chat, { updatedAt: ended });
    Object.assign(chat.messages[1], {
      status: 'complete',
      blocks: [{ type: 'markdown', text: 'It is wider.' }],
    });
    await state({ revision, workspace: shared });
    await expect(row('Widen the map').locator('.conversation-finished')).toBeVisible({
      timeout: 30_000,
    });
    await expect.poll(() => stands(row('Widen the map'))).toEqual(done);

    // History looks as it always did.
    await page.getByRole('tab', { name: /^History/ }).click();
    await expect(row('Name the bays')).toBeVisible();
    await expect
      .poll(() => stands(row('Name the bays')))
      .toEqual({ ...atWork, name: '--text-secondary' });
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});
