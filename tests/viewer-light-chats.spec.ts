import { signInPwa, viewerCache } from './pwa-helper';
import { test, expect } from '@playwright/test';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { emptyShared } from '../src/lib/sync';
import { workspaceSchema, type Conversation, type Message } from '../src/lib/domain';

// The Viewer holds chats without the work their replies recorded, nor the source of the pages
// they showed, which the relay keeps, and reads a chat whole to show it (src/lib/light-chats.ts,
// docs/decisions/the-phone-is-only-a-viewer.md).
const command = 'npm run build -- --mode viewer-check';
const changed = 'src/viewer-check.ts';
const pageText = 'The whole report, kept on the relay.';

function workspace() {
  const shared = emptyShared();
  const [computer, environment, account, connection] = Array.from({ length: 4 }, () =>
    crypto.randomUUID(),
  );
  shared.fleet.computers.push({ id: computer, name: 'Light chats computer' });
  shared.fleet.environments.push({
    id: environment,
    computerId: computer,
    name: 'Light chats environment',
    platform: 'linux',
  });
  shared.fleet.accounts.push({
    id: account,
    name: 'Light chats account',
    provider: 'codex',
    purpose: 'personal',
  });
  shared.fleet.connections.push({
    id: connection,
    environmentId: environment,
    accountId: account,
    profile: 'existing',
  });
  const settings = {
    connectionId: connection,
    provider: 'codex' as const,
    model: '',
    reasoning: '' as const,
    instructions: '',
  };
  const chat = (title: string, reply: Record<string, unknown>): Conversation => ({
    id: crypto.randomUUID(),
    title,
    settings,
    location: { computerId: computer, environmentId: environment, path: '/home/light' },
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user' as const,
        status: 'complete' as const,
        createdAt: new Date().toISOString(),
        blocks: [{ type: 'markdown' as const, text: `${title}, please.` }],
      },
      {
        id: crypto.randomUUID(),
        role: 'assistant' as const,
        createdAt: new Date().toISOString(),
        runId: crypto.randomUUID(),
        settings,
        ...reply,
      } as Message,
    ],
  });
  shared.conversations.push(
    chat('Fix the build', {
      status: 'complete',
      blocks: [
        {
          type: 'reasoning',
          id: 'r1',
          revision: 1,
          text: 'Checking the build output first.',
          truncated: false,
        },
        {
          type: 'activity',
          text: `Ran ${command}`,
          tool: {
            id: 'call-1',
            revision: 2,
            category: 'tool',
            name: 'Bash',
            status: 'complete',
            command,
            facts: [],
            sources: [],
            agents: [],
          },
        },
        { type: 'markdown', text: 'The build passes again.' },
      ],
      artifacts: [
        {
          id: 'build-report',
          revision: 1,
          title: 'Build report',
          language: 'html',
          source: `<!doctype html><title>Build report</title><p>${pageText}</p>`,
        },
      ],
      fileChanges: {
        revision: 1,
        limited: false,
        edits: [
          {
            id: 'edit-1',
            files: [
              {
                path: changed,
                kind: 'modified',
                hunks: [
                  {
                    oldStart: 1,
                    oldLines: 1,
                    newStart: 1,
                    newLines: 1,
                    lines: ['-export const broken = true;', '+export const broken = false;'],
                  },
                ],
              },
            ],
          },
        ],
      },
    }),
    chat('Still running elsewhere', {
      status: 'running',
      blocks: [{ type: 'markdown', text: 'Working on it' }],
    }),
  );
  return shared;
}

test('the Viewer keeps chats light, shows the open chat whole and never erases recorded work', async ({
  page,
}) => {
  test.setTimeout(90_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-light-chats-'));
  const token = 'synthetic-viewer-light-chats-owner-key';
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
    return (await response.json()).workspace as ReturnType<typeof workspace>;
  };
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  try {
    const seeded = workspace();
    await state({ revision: 0, workspace: seeded });
    const [build, running] = seeded.conversations;
    await page.goto(url);
    await signInPwa(page, token);
    // Nothing the replies recorded is kept in this browser, while their text is.
    await expect
      .poll(async () => JSON.stringify(await viewerCache(page)))
      .toContain('The build passes again.');
    const cache = JSON.stringify(await viewerCache(page));
    expect(cache).not.toContain(command);
    expect(cache).not.toContain(changed);
    expect(cache).not.toContain('Checking the build output first.');
    expect(cache).not.toContain(pageText);

    // Opening the chat reads it whole: its Work history, Files edited and page are there.
    await page.getByRole('tab', { name: /^Active/ }).click();
    await page.getByRole('button', { name: 'Fix the build', exact: true }).click();
    await expect(page.getByText('The build passes again.', { exact: true })).toBeVisible();
    await expect(
      page.getByRole('button', { name: 'Build report Open HTML', exact: true }),
    ).toBeVisible();
    await page.locator('summary[aria-label="Work history"]').click();
    await expect(page.getByText('Ran 1 command', { exact: true })).toBeVisible();
    await page.getByRole('button', { name: /^Files edited/ }).click();
    await expect(page.getByText(changed).first()).toBeVisible();
    const shown = JSON.stringify(await viewerCache(page));
    expect(shown).not.toContain(command);
    expect(shown).not.toContain(pageText);

    // A fork copies the recorded work, which reaches the relay with it.
    await page.getByRole('button', { name: 'Fork conversation', exact: true }).click();
    await expect(page.locator('.page-title')).toHaveText('Fix the build (fork)');
    await expect
      .poll(async () => (await state()).conversations.find((c) => c.title.endsWith('(fork)')))
      .toBeTruthy();
    const fork = (await state()).conversations.find((c) => c.title.endsWith('(fork)'))!;
    expect(JSON.stringify(fork)).toContain(command);
    expect(JSON.stringify(fork)).toContain(changed);
    expect(JSON.stringify(fork)).toContain(pageText);

    // An edit here goes out light, and the relay keeps the work it left out.
    await page.getByRole('tab', { name: /^Active/ }).click();
    await page.getByRole('button', { name: 'Fix the build', exact: true }).click();
    await page.getByRole('button', { name: 'Move to history', exact: true }).click();
    await expect
      .poll(async () => (await state()).conversations.find((c) => c.id === build.id)?.archived)
      .toBe(true);
    const moved = (await state()).conversations.find((c) => c.id === build.id)!;
    expect(moved.messages).toEqual(build.messages);

    // A reload of the Viewer stops nothing: the reply another computer runs stays running.
    await page.reload();
    await expect(page.locator('.app-shell')).toBeVisible();
    await page.waitForTimeout(6_000);
    const after = await state();
    expect(after.conversations.find((c) => c.id === running.id)).toEqual(running);
    expect(after.conversations.filter((c) => c.title.includes('conflict copy'))).toHaveLength(0);

    // The reply ends on its computer while the chat is open here: its work shows as it arrives.
    await page.getByRole('tab', { name: /^Active/ }).click();
    await page.getByRole('button', { name: 'Still running elsewhere', exact: true }).click();
    await expect(page.locator('summary[aria-label="Work history"]')).toHaveCount(0);
    const { revision } = await (
      await fetch(`${url}/v1/state/revision`, {
        headers: { authorization: `Bearer ${token}`, 'x-environment-id': crypto.randomUUID() },
      })
    ).json();
    expect(revision).toEqual(expect.any(Number));
    const finished = structuredClone(after);
    const ended = finished.conversations.find((c) => c.id === running.id)!;
    ended.messages[1].status = 'complete';
    // A new exchange arrives with it, whose reply recorded work too.
    ended.messages.push(
      { ...build.messages[0], id: crypto.randomUUID() },
      {
        ...build.messages[1],
        id: crypto.randomUUID(),
        blocks: [build.messages[1].blocks[1], { type: 'markdown', text: 'Done elsewhere.' }],
      },
    );
    await state({ revision, workspace: finished });
    await expect(page.getByText('Done elsewhere.', { exact: true })).toBeVisible();
    await expect(page.locator('summary[aria-label="Work history"]')).toHaveCount(1);
    await page.locator('summary[aria-label="Work history"]').click();
    await expect(page.getByText('Ran 1 command', { exact: true })).toBeVisible();

    // An export holds every chat whole.
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const download = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Export workspace', exact: true }).click();
    const exported = JSON.parse(readFileSync((await (await download).path())!, 'utf8'));
    const copy = exported.conversations.find((c: { id: string }) => c.id === build.id);
    expect(copy.messages).toEqual(build.messages);
    expect(exported.conversations).toHaveLength(3);
    expect(errors).toEqual([]);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

test('a copy saved while chats kept their pages is read from the relay once, keeping this device’s settings', async ({
  page,
}) => {
  test.setTimeout(90_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-light-pages-'));
  const token = 'synthetic-viewer-light-pages-owner-key';
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  try {
    const seeded = workspace();
    const seed = await fetch(`${url}/v1/state`, {
      method: 'PUT',
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': crypto.randomUUID(),
        'content-type': 'application/json',
      },
      body: JSON.stringify({ revision: 0, workspace: seeded }),
    });
    expect(seed.status).toBe(200);
    const [build] = seeded.conversations;
    await page.goto(url);
    await signInPwa(page, token);
    const index = async () => {
      const cache = await viewerCache(page);
      const key = Object.keys(cache).find((name) => name.endsWith(':index'))!;
      return { key, value: JSON.parse(cache[key]), cache };
    };
    await expect.poll(async () => (await index()).value.pages).toBe(true);
    const { key } = await index();
    const chatKey = key.replace(/:index$/, `:chat:${build.id}`);
    // Made what 1.5.3 saved: no mark in the index, and the page's source in the chat.
    await page.evaluate(
      ({ key, chatKey, reply }) =>
        new Promise<void>((done, fail) => {
          const opened = indexedDB.open('agent-studio');
          opened.onerror = () => fail(opened.error);
          opened.onsuccess = () => {
            const database = opened.result;
            const transaction = database.transaction('private-workspaces', 'readwrite');
            const store = transaction.objectStore('private-workspaces');
            const index = store.get(key);
            index.onsuccess = () => {
              const value = JSON.parse(index.result);
              delete value.pages;
              value.preferences = { ...value.preferences, balanceAccounts: true };
              store.put(JSON.stringify(value), key);
            };
            const chat = store.get(chatKey);
            chat.onsuccess = () => {
              const value = JSON.parse(chat.result);
              value.messages[1] = reply;
              store.put(JSON.stringify(value), chatKey);
            };
            transaction.oncomplete = () => {
              database.close();
              done();
            };
            transaction.onerror = () => fail(transaction.error);
          };
        }),
      { key, chatKey, reply: build.messages[1] },
    );
    expect(JSON.stringify((await index()).cache)).toContain(pageText);
    const reads: string[] = [];
    page.on('request', (request) => {
      if (request.url().includes('/v1/state')) reads.push(request.url().replace(url, ''));
    });
    await page.reload();
    await expect(page.locator('.app-shell')).toBeVisible();
    // It started from the relay's light chats, and saved them so, with its own settings kept.
    await expect.poll(async () => (await index()).value.pages).toBe(true);
    expect(reads).toContain('/v1/state?light=1&pages=1');
    const after = await index();
    expect(after.value.preferences.balanceAccounts).toBe(true);
    expect(JSON.stringify(after.cache)).not.toContain(pageText);
    expect(JSON.stringify(after.cache)).toContain('The build passes again.');
    // The next start reads the copy again.
    reads.length = 0;
    await page.reload();
    await expect(page.locator('.app-shell')).toBeVisible();
    await page.getByRole('tab', { name: /^Active/ }).click();
    await expect(page.getByRole('button', { name: 'Fix the build', exact: true })).toBeVisible();
    expect(reads).not.toContain('/v1/state?light=1&pages=1');
    expect(errors).toEqual([]);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

test('the Viewer opens a chat again where the reader left it, once it has read it whole @webkit', async ({
  page,
}) => {
  test.setTimeout(90_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-light-places-'));
  const token = 'synthetic-viewer-light-places-owner-key';
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  // Chats read whole wait for this before they arrive.
  let arrival: Promise<void> | undefined;
  const handleRequest = server.listeners('request')[0];
  server.removeAllListeners('request');
  server.on('request', (request, response) => {
    const handle = () => handleRequest.call(server, request, response);
    if (arrival && request.url === '/v1/state/chats') void arrival.then(handle);
    else handle();
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  try {
    const seeded = workspace();
    // A reply with many calls and a long answer, read inside its Work history.
    const reply = seeded.conversations[0].messages[1];
    reply.blocks = [
      ...Array.from({ length: 12 }, (_, i) => ({
        type: 'activity' as const,
        text: `Ran ${command} ${i}`,
        tool: {
          id: `call-${i}`,
          revision: 1,
          category: 'tool' as const,
          name: 'Bash',
          status: 'complete' as const,
          command: `${command} ${i}`,
          facts: [],
          sources: [],
          agents: [],
        },
      })),
      {
        type: 'markdown' as const,
        text: Array.from({ length: 40 }, (_, i) => `Answer paragraph ${i + 1}.`).join('\n\n'),
      },
    ];
    const seed = await fetch(`${url}/v1/state`, {
      method: 'PUT',
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': crypto.randomUUID(),
        'content-type': 'application/json',
      },
      body: JSON.stringify({ revision: 0, workspace: seeded }),
    });
    expect(seed.status).toBe(200);
    await page.goto(url);
    await signInPwa(page, token);
    await page.getByRole('tab', { name: /^Active/ }).click();
    const open = (title: string) => page.getByRole('button', { name: title, exact: true }).click();
    const below = () =>
      page
        .locator('.chat-scroll')
        .evaluate((scroll) =>
          Math.round(
            scroll.querySelectorAll('.tool-card')[8].getBoundingClientRect().top -
              scroll.getBoundingClientRect().top,
          ),
        );
    await open('Fix the build');
    await page.locator('summary[aria-label="Work history"]').click();
    await page.locator('.activity-group > summary').first().click();
    await expect(page.locator('.tool-card')).toHaveCount(12);
    await page.locator('.chat-scroll').evaluate((scroll) => {
      const call = scroll.querySelectorAll('.tool-card')[8];
      scroll.scrollTop +=
        call.getBoundingClientRect().top - scroll.getBoundingClientRect().top - 60;
    });
    await page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
    const call = await below();
    expect(Math.abs(call - 60)).toBeLessThanOrEqual(1);

    // Left, the chat goes light; shown again, it is read whole and opens as it was left.
    await open('Still running elsewhere');
    await expect(page.locator('summary[aria-label="Work history"]')).toHaveCount(0);
    await open('Fix the build');
    await expect(page.locator('.activity-summary')).toHaveAttribute('open', '');
    await expect(page.locator('.activity-group').first()).toHaveAttribute('open', '');
    await expect.poll(async () => Math.abs((await below()) - call)).toBeLessThanOrEqual(1);

    // Left again before the rest of it arrived, it keeps that place.
    let arrive = () => {};
    arrival = new Promise<void>((done) => (arrive = done));
    await open('Still running elsewhere');
    await expect(page.getByText('Answer paragraph 1.', { exact: true })).toHaveCount(0);
    await open('Fix the build');
    await expect(page.getByText('Answer paragraph 1.', { exact: true })).toBeAttached();
    await expect(page.locator('.activity-summary')).toHaveCount(0);
    await open('Still running elsewhere');
    await expect(page.getByText('Answer paragraph 1.', { exact: true })).toHaveCount(0);
    arrive();
    await open('Fix the build');
    await expect(page.locator('.activity-group').first()).toHaveAttribute('open', '');
    await expect.poll(async () => Math.abs((await below()) - call)).toBeLessThanOrEqual(1);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

// The last comment of a reply stands for an answer it lacks, which comes with its work alone.
test('the Viewer reads on in the words of a reply that ended meanwhile, once it has them @webkit', async ({
  page,
}) => {
  test.setTimeout(90_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-light-words-'));
  const token = 'synthetic-viewer-light-words-owner-key';
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  let arrival: Promise<void> | undefined;
  const handleRequest = server.listeners('request')[0];
  server.removeAllListeners('request');
  server.on('request', (request, response) => {
    const handle = () => handleRequest.call(server, request, response);
    if (arrival && request.url === '/v1/state/chats') void arrival.then(handle);
    else handle();
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const headers = {
    authorization: `Bearer ${token}`,
    'x-environment-id': crypto.randomUUID(),
    'content-type': 'application/json',
  };
  try {
    const seeded = workspace();
    const chat = seeded.conversations[0];
    const reply = chat.messages[1];
    reply.status = 'running';
    reply.blocks = [
      ...Array.from({ length: 12 }, (_, i) => ({
        type: 'activity' as const,
        text: `Ran ${command} ${i}`,
        tool: {
          id: `call-${i}`,
          revision: 1,
          category: 'tool' as const,
          name: 'Bash',
          status: 'complete' as const,
          command: `${command} ${i}`,
          facts: [],
          sources: [],
          agents: [],
        },
      })),
      {
        type: 'activity' as const,
        text: Array.from({ length: 60 }, (_, i) => `Told paragraph ${i + 1}.`).join('\n\n'),
        progress: { id: 'last', revision: 1 },
      },
    ];
    const seed = await fetch(`${url}/v1/state`, {
      method: 'PUT',
      headers,
      body: JSON.stringify({ revision: 0, workspace: seeded }),
    });
    expect(seed.status).toBe(200);
    await page.goto(url);
    await signInPwa(page, token);
    await page.getByRole('tab', { name: /^Active/ }).click();
    const open = (title: string) => page.getByRole('button', { name: title, exact: true }).click();
    const read = page.getByText('Told paragraph 30.', { exact: true });
    const below = () =>
      read.evaluate(
        (el) =>
          el.getBoundingClientRect().top -
          document.querySelector('.chat-scroll')!.getBoundingClientRect().top,
      );
    await open('Fix the build');
    await expect(read).toBeAttached();
    await read.evaluate((el) => {
      const scroll = document.querySelector('.chat-scroll')!;
      scroll.scrollTop += el.getBoundingClientRect().top - scroll.getBoundingClientRect().top + 7;
    });
    await page.waitForTimeout(600);
    const place = await below();
    await open('Still running elsewhere');
    await expect(read).toHaveCount(0);
    // It ends as the reader is elsewhere, and what it said comes a while after they are back.
    const state = await (await fetch(`${url}/v1/state`, { headers })).json();
    const ended = state.workspace.conversations.find((own: Conversation) => own.id === chat.id);
    ended.messages[1].status = 'complete';
    ended.updatedAt = new Date().toISOString();
    const patch = await fetch(`${url}/v1/state/patch`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ revision: state.revision, upsert: [ended] }),
    });
    expect(patch.status).toBe(200);
    let arrive = () => {};
    arrival = new Promise<void>((done) => (arrive = done));
    await page.waitForTimeout(4000);
    await open('Fix the build');
    await page.waitForTimeout(500);
    arrive();
    await expect(read).toBeAttached({ timeout: 15_000 });
    // The same line, though not to the pixel: words that are written come up by 6 of them as they are drawn.
    await expect.poll(async () => Math.abs((await below()) - place)).toBeLessThan(8);
    await page.waitForTimeout(500);
    expect(Math.abs((await below()) - place)).toBeLessThan(8);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

test('a step of the long chat a phone shows loads what came with it, and not all of it again @webkit', async ({
  page,
}) => {
  test.setTimeout(90_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-light-pieces-'));
  const token = 'synthetic-viewer-light-pieces-owner-key';
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const headers = {
    authorization: `Bearer ${token}`,
    'x-environment-id': crypto.randomUUID(),
    'content-type': 'application/json',
  };
  // What the page loads of chats, in bytes.
  let loaded = 0;
  page.on('response', async (response) => {
    if (/\/v1\/(state\/chats|pieces)$/.test(response.url()))
      loaded += (await response.body().catch(() => Buffer.alloc(0))).length;
  });
  try {
    const seeded = workspace();
    const chat = seeded.conversations[0];
    const reply = chat.messages[1];
    const step = (n: number) => [
      {
        type: 'activity' as const,
        text: `Ran step ${n}`,
        tool: {
          id: `call-${n}`,
          revision: 1,
          category: 'tool' as const,
          name: 'Bash',
          status: 'complete' as const,
          command: `echo ${String(n).repeat(3000)}`,
          facts: [],
          sources: [],
          agents: [],
        },
      },
      {
        type: 'activity' as const,
        text: `Step ${n} is done.`,
        progress: { id: `said-${n}`, revision: 1 },
      },
    ];
    reply.status = 'running';
    reply.blocks = Array.from({ length: 100 }, (_, n) => step(n)).flat();
    reply.artifacts![0].source += `<!-- ${'x'.repeat(500_000)} -->`;
    const seed = await fetch(`${url}/v1/state`, {
      method: 'PUT',
      headers,
      body: JSON.stringify({ revision: 0, workspace: seeded }),
    });
    expect(seed.status).toBe(200);
    await page.goto(url);
    await signInPwa(page, token);
    await page.getByRole('tab', { name: /^Active/ }).click();
    await page.getByRole('button', { name: chat.title, exact: true }).click();
    await expect(page.getByText('Step 99 is done.', { exact: true })).toBeVisible();
    await expect.poll(() => loaded).toBeGreaterThan(800_000);
    // The reply goes on, on its computer.
    for (const n of [100, 101, 102]) {
      loaded = 0;
      reply.blocks.push(...step(n));
      const { revision } = await (await fetch(`${url}/v1/state/revision`, { headers })).json();
      const patch = await fetch(`${url}/v1/state/patch`, {
        method: 'POST',
        headers,
        body: JSON.stringify({ revision, upsert: [chat] }),
      });
      expect(patch.status).toBe(200);
      await expect(page.getByText(`Step ${n} is done.`, { exact: true })).toBeVisible();
      await expect.poll(() => loaded).toBeGreaterThan(1000);
      expect(loaded).toBeLessThan(150_000);
    }
    // All of it is there: the first step, and the page the reply showed.
    await expect(page.getByText('Step 0 is done.', { exact: true })).toBeAttached();
    await expect(
      page.getByRole('button', { name: 'Build report Open HTML', exact: true }),
    ).toBeAttached();
    // It ends, and the relay then loses what it did: what it said is there all the same.
    reply.status = 'complete';
    reply.blocks.push({ type: 'markdown', text: 'All of it is done.' });
    const { revision } = await (await fetch(`${url}/v1/state/revision`, { headers })).json();
    await fetch(`${url}/v1/state/patch`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ revision, upsert: [chat] }),
    });
    await expect(page.getByText('All of it is done.', { exact: true })).toBeVisible();
    // Of one that lost only its page an export has all else, and says what it lacks. A phone that shows the
    // chat has the page itself.
    const pieces = join(directory, 'pieces');
    const files = readdirSync(pieces, { recursive: true, encoding: 'utf8' });
    const shown = files.filter((file) => /[0-9a-f]{64}$/.test(file));
    rmSync(
      join(
        pieces,
        shown.find((file) => statSync(join(pieces, file)).size > 400_000)!,
      ),
    );
    await page.reload();
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const download = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Export workspace', exact: true }).click();
    const exported = JSON.parse(readFileSync((await (await download).path())!, 'utf8'));
    const copy = exported.conversations.find((c: { id: string }) => c.id === chat.id);
    expect(copy.messages[1].blocks).toEqual(reply.blocks);
    expect(copy.messages[1].artifacts).toEqual([]);
    expect(workspaceSchema.safeParse(exported).error).toBeUndefined();
    await expect(
      page.getByText(
        `The relay has lost a part of “${chat.title}”, which this file lacks as well.`,
      ),
    ).toBeVisible();
    // Who opens it reads what was said, and why that is all. What else of it there is comes once.
    await page.getByRole('tab', { name: /^Active/ }).click();
    await page.getByRole('button', { name: chat.title, exact: true }).click();
    await expect(page.getByText('All of it is done.', { exact: true })).toBeVisible();
    await expect(page.getByText(`The relay has lost a part of “${chat.title}”.`)).toBeVisible();
    await expect.poll(() => loaded).toBeGreaterThan(300_000);
    loaded = 0;
    for (let polls = 0; polls < 3; polls++)
      await page.waitForResponse((response) => response.url().endsWith('/v1/state/revision'));
    expect(loaded).toBe(0);
    rmSync(pieces, { recursive: true });
    await page.reload();
    await page.getByRole('tab', { name: /^Active/ }).click();
    await page.getByRole('button', { name: chat.title, exact: true }).click();
    await expect(page.getByText('All of it is done.', { exact: true })).toBeVisible();
    await expect(page.getByText('Step 0 is done.', { exact: true })).toHaveCount(0);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});

test('what a reply showed on the way waits for the work that tells where it stands', async ({
  page,
}) => {
  test.setTimeout(90_000);
  const directory = mkdtempSync(join(tmpdir(), 'studio-light-shown-'));
  const token = 'synthetic-viewer-light-shown-owner-key';
  const server = createRelay({ token, directory, webDirectory: resolve('build') });
  // Chats read whole wait for this before they arrive.
  let arrival: Promise<void> | undefined;
  let arrive = () => {};
  const hold = () => (arrival = new Promise<void>((done) => (arrive = done)));
  const handleRequest = server.listeners('request')[0];
  server.removeAllListeners('request');
  server.on('request', (request, response) => {
    const handle = () => handleRequest.call(server, request, response);
    if (arrival && request.url === '/v1/state/chats') void arrival.then(handle);
    else handle();
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  try {
    const seeded = workspace();
    const [build, running] = seeded.conversations.map((chat) => chat.messages[1]);
    const call = (id: string, name: string, facts = {}) => ({
      type: 'activity' as const,
      text: name,
      tool: {
        id: `claude:toolu_${id}`,
        revision: 1,
        category: 'tool' as const,
        name,
        status: 'complete' as const,
        facts: [],
        sources: [],
        agents: [],
        ...facts,
      },
    });
    const send = (id: string) => call(id, 'mcp__agent_studio__send_files');
    const sent = (message: Message, id: string) => ({
      id,
      revision: 1,
      runId: message.runId!,
      toolId: `toolu_${id}`,
      caption: `Sent as ${id}`,
      files: [
        { index: 0, name: `${id}.png`, mediaType: 'image/png', bytes: 90, width: 8, height: 6 },
      ],
    });
    build.blocks = [
      send('sketch'),
      { type: 'activity', text: 'Both hold.', progress: { id: 'p1', revision: 1 } },
      send('final'),
      { type: 'markdown', text: 'The build passes again.\n\n<!-- files:final -->' },
    ];
    build.sentFiles = [sent(build, 'sketch'), sent(build, 'final')];
    running.blocks = [send('first'), call('bake', 'Bash', { command })];
    running.sentFiles = [sent(running, 'first')];
    const seed = await fetch(`${url}/v1/state`, {
      method: 'PUT',
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': crypto.randomUUID(),
        'content-type': 'application/json',
      },
      body: JSON.stringify({ revision: 0, workspace: seeded }),
    });
    expect(seed.status).toBe(200);
    await page.goto(url);
    await signInPwa(page, token);
    await page.getByRole('tab', { name: /^Active/ }).click();
    const open = (title: string) => page.getByRole('button', { name: title, exact: true }).click();
    const shown = (id: string) => page.getByText(`Sent as ${id}`, { exact: true });
    const history = page.locator('summary[aria-label="Work history"]');

    // What the answer places shows at once, and what was sent before it folds away with the work.
    hold();
    await open('Fix the build');
    await expect(page.getByText('The build passes again.', { exact: true })).toBeVisible();
    await expect(shown('final')).toBeVisible();
    await expect(shown('sketch')).toHaveCount(0);
    await expect(history).toHaveCount(0);
    arrive();
    await expect(history).toHaveCount(1);
    await expect(shown('sketch')).toHaveCount(0);
    await history.click();
    await expect(shown('sketch')).toBeVisible();
    await expect(shown('final')).toHaveCount(1);

    // A reply that runs goes on under what it sent.
    hold();
    await open('Still running elsewhere');
    await expect(page.getByText('Still running elsewhere, please.', { exact: true })).toBeVisible();
    await expect(shown('first')).toHaveCount(0);
    arrive();
    await expect(shown('first')).toBeVisible();
    const [picture, next] = await Promise.all([
      shown('first').boundingBox(),
      page.getByTitle(command, { exact: true }).boundingBox(),
    ]);
    expect(next!.y).toBeGreaterThan(picture!.y + picture!.height);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
    rmSync(directory, { recursive: true, force: true });
  }
});
