import { test, expect } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { initialWorkspace } from '../src/lib/domain';
import { seedAndPairPwa } from './pwa-helper';

// What its user wrote on a sub-agent's page goes to the agent of its chat with whom it is about beside it
// (`Message.about`), which an app from before leaves out: its agent would take the words for its own. So a phone
// that tries such a message again asks what the chat's computer says of itself.
for (const knows of [false, true]) {
  test(`trying a message about a sub-agent again ${knows ? 'reaches a computer that knows them' : 'asks for an update of one that does not'}`, async ({
    page,
  }) => {
    const directory = mkdtempSync(join(tmpdir(), 'studio-about-pwa-'));
    const token = 'synthetic-about-relay-fixture-token';
    const server = createRelay({ token, directory, webDirectory: resolve('build') });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
    const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    const [host, computer, account, connection] = Array.from({ length: 4 }, () =>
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
    const about = { id: 'gaps', name: '/root/gaps' };
    const workspace = initialWorkspace();
    workspace.fleet = {
      computers: [{ id: computer, name: 'Laptop' }],
      environments: [{ id: host, computerId: computer, name: 'Windows', platform: 'windows' }],
      accounts: [{ id: account, name: 'Work', provider: 'codex', purpose: 'personal' }],
      connections: [
        { id: connection, environmentId: host, accountId: account, profile: 'existing' },
      ],
    };
    workspace.conversations.push({
      id: crypto.randomUUID(),
      title: 'Tide tables',
      createdAt: now,
      updatedAt: now,
      location: { computerId: computer, environmentId: host, path: 'C:\\Tides' },
      settings,
      messages: [
        {
          id: crypto.randomUUID(),
          role: 'user',
          status: 'complete',
          createdAt: now,
          blocks: [{ type: 'markdown', text: 'Look at the ebb once more.' }],
          about,
        },
        {
          id: crypto.randomUUID(),
          role: 'assistant',
          status: 'error',
          error: 'The connection was lost.',
          createdAt: now,
          runId: crypto.randomUUID(),
          settings,
          blocks: [],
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
          ...(knows ? { subAgents: true } : {}),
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
          if (isRun) runs.push(job.args);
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
      const says = 'Update Agent Studio on Laptop to write to its sub-agents.';
      if (knows) {
        await expect.poll(() => runs.length, { timeout: 20_000 }).toBe(1);
        expect(runs[0].request.messages.at(-1).about ?? runs[0].request.about).toEqual(about);
        await expect(page.getByText(says)).toHaveCount(0);
      } else {
        await expect(page.getByText(says)).toBeVisible();
        expect(runs).toEqual([]);
        // What failed stays, to be tried again once that is done.
        await expect(retry).toBeEnabled();
      }
    } finally {
      clearInterval(timer);
      await new Promise((done) => server.close(done));
      rmSync(directory, { recursive: true, force: true });
    }
  });
}
