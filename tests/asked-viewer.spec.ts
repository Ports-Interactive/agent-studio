import { test, expect } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { initialWorkspace, type Message } from '../src/lib/domain';
import { seedAndPairPwa } from './pwa-helper';

// What another chat's agent asked for ends with its answer, of which that agent alone hears, also where a phone
// has the reply tried again: its request says so to the computer that runs it, which may have it before the chat,
// and to the relay, which else would alert somebody. It names every chat the request came through, by which no
// workflow sets itself off. What its user asked stays theirs.
for (const asked of [true, false]) {
  test(`trying a reply again on a phone goes on for ${asked ? 'the agent that had asked' : 'its user'}`, async ({
    page,
  }) => {
    const directory = mkdtempSync(join(tmpdir(), 'studio-asked-pwa-'));
    const token = 'synthetic-asked-relay-fixture-token';
    const server = createRelay({ token, directory, webDirectory: resolve('build') });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
    const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    const [host, computer, account, connection, asker, needed] = Array.from({ length: 6 }, () =>
      crypto.randomUUID(),
    );
    const now = new Date().toISOString();
    const settings = {
      provider: 'codex' as const,
      model: '',
      reasoning: '' as const,
      instructions: '',
      connectionId: connection,
    };
    const workspace = initialWorkspace();
    workspace.fleet = {
      computers: [{ id: computer, name: 'Laptop' }],
      environments: [{ id: host, computerId: computer, name: 'Windows', platform: 'windows' }],
      accounts: [{ id: account, name: 'Work', provider: 'codex', purpose: 'personal' }],
      connections: [
        { id: connection, environmentId: host, accountId: account, profile: 'existing' },
      ],
    };
    const wish: Message = {
      id: crypto.randomUUID(),
      role: 'user',
      status: 'complete',
      createdAt: now,
      blocks: [{ type: 'markdown', text: 'How high is the ebb?' }],
      ...(asked
        ? {
            senders: [{ chatId: asker, name: 'Harbor' }],
            answerTo: asker,
            neededFor: needed,
            askedThrough: [asker],
          }
        : {}),
    };
    const chat = crypto.randomUUID();
    workspace.conversations.push({
      id: chat,
      title: 'Tide tables',
      createdAt: now,
      updatedAt: now,
      location: { computerId: computer, environmentId: host, path: 'C:\\Tides' },
      // Its user has it stay at work for days.
      settings: { ...settings, persistent: true },
      messages: [
        wish,
        {
          id: crypto.randomUUID(),
          role: 'assistant',
          status: 'error',
          error: 'Overloaded',
          createdAt: now,
          runId: crypto.randomUUID(),
          settings,
          blocks: [],
          // What it told on the way stays, so a message has it go on.
          interim: [{ id: 'told', at: now }],
        },
      ],
    });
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
      return response.json();
    };
    // The laptop, which answers what it is asked and runs nothing.
    const runs: any[] = [];
    let busy = false;
    const worker = async () => {
      if (busy) return;
      busy = true;
      try {
        await call('POST', 'heartbeat', {
          environmentId: host,
          queues: true,
          connections: [
            {
              connectionId: connection,
              installed: true,
              auth: 'ready',
              detail: 'Synthetic executor',
              version: 'test',
            },
          ],
          running: [],
        });
        for (const job of await call('GET', 'jobs')) {
          const isRun = job.method === 'run';
          if (isRun) runs.push(job.args.request);
          const models = {
            codex: [{ id: '', name: 'CLI default', reasoningLevels: [], defaultReasoning: '' }],
            claude: [],
            gemini: [],
          };
          const result = job.method === 'models' ? models : null;
          await call('PUT', `jobs/${job.id}`, {
            status: isRun ? 'error' : 'complete',
            events: [],
            ...(isRun ? { error: 'Nothing runs here.' } : { result }),
          });
        }
      } finally {
        busy = false;
      }
    };
    await worker();
    const timer = setInterval(() => void worker().catch(() => {}), 300);
    try {
      await page.setViewportSize({ width: 390, height: 844 });
      await seedAndPairPwa(page, url, token, workspace);
      await page.getByRole('button', { name: 'Open conversations', exact: true }).click();
      await page.getByRole('button', { name: /^Tide tables(,|$)/ }).click();
      const retry = page.getByRole('button', { name: 'Retry', exact: true });
      await expect(retry).toBeEnabled({ timeout: 20_000 });
      await retry.click();
      await expect.poll(() => runs.length, { timeout: 20_000 }).toBe(1);
      const [request] = runs;
      expect(request.messages.at(-1).text).toContain('Continue the previous request.');
      const { id: _id, role: _role, ...says } = request.answers;
      const goesOnWith = wish.id;
      expect([request.agent.persistent, request.worksFor, says]).toEqual(
        asked
          ? [undefined, asker, { goesOnWith, answerTo: asker, askedThrough: [asker] }]
          : [true, undefined, { goesOnWith }],
      );
    } finally {
      clearInterval(timer);
      await new Promise((done) => server.close(done));
      rmSync(directory, { recursive: true, force: true });
    }
  });
}
