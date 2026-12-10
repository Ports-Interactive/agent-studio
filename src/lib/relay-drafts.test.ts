import { afterEach, describe, expect, it } from 'vitest';
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createRelay } from '../../relay/server.ts';
import { clearedKept } from '../../relay/drafts.ts';

const cleanup: (() => Promise<void> | void)[] = [];
afterEach(async () => {
  for (const close of cleanup.splice(0)) await close();
});

const token = 'synthetic-drafts-pairing-key-'.repeat(2);
async function relay(directory = mkdtempSync(join(tmpdir(), 'agent-studio-drafts-'))) {
  let time = Date.parse('2026-12-10T12:00:00Z');
  const server = createRelay({ token, directory, now: () => time });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as { port: number };
  const device = crypto.randomUUID();
  const call = async (method: string, path: string, body?: unknown) => {
    const response = await fetch(`http://127.0.0.1:${port}/v1/${path}`, {
      method,
      headers: {
        authorization: `Bearer ${token}`,
        'x-environment-id': device,
        'content-type': 'application/json',
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: response.status, body: (await response.json()) as any };
  };
  let closed: Promise<void> | undefined;
  const close = () =>
    (closed ??= new Promise<void>((resolve, reject) =>
      server.close((e) => (e ? reject(e) : resolve())),
    ));
  cleanup.push(close);
  return { call, directory, close, advance: (ms: number) => (time += ms) };
}
const chat = `chat:${crypto.randomUUID()}`;
const scratch = `scratch:${crypto.randomUUID()}`;

describe('relay drafts', () => {
  it('are taken from devices that saw the one they replace, and answer what changed', async () => {
    const r = await relay();
    cleanup.push(() => rmSync(r.directory, { recursive: true, force: true }));
    const store = (await r.call('GET', 'state/revision')).body.drafts;
    expect(store).toEqual({ id: expect.any(String), revision: 0 });
    const read = async (since: number) => (await r.call('POST', 'drafts/read', { since })).body;
    const write = async (since: number, ...drafts: unknown[]) =>
      (await r.call('POST', 'drafts/write', { since, drafts })).body;
    expect(await read(0)).toEqual({ ...store, drafts: [] });

    const first = { key: chat, text: 'Unsent reply', updatedAt: 100 };
    expect(await write(0, first)).toEqual({ id: store.id, revision: 1, drafts: [first] });
    expect((await r.call('GET', 'state/revision')).body.drafts).toEqual({ ...store, revision: 1 });
    // A device that had not seen it, or had seen an earlier one, gets it instead.
    const unseen = { key: chat, text: 'Typed elsewhere', updatedAt: 150 };
    for (const draft of [unseen, { ...unseen, base: 90 }])
      expect(await write(1, draft)).toEqual({ id: store.id, revision: 1, drafts: [first] });
    // One that had replaces it, at a later time.
    const second = { key: chat, text: 'Unsent reply, and more', updatedAt: 200 };
    expect(await write(1, { ...second, updatedAt: 100, base: 100 })).toMatchObject({ revision: 1 });
    expect(await write(1, { ...second, base: 100 })).toEqual({
      id: store.id,
      revision: 2,
      drafts: [second],
    });
    // The same draft sent again, as after an answer that was lost, changes nothing.
    expect(await write(2, { ...second, base: 100 })).toEqual({
      id: store.id,
      revision: 2,
      drafts: [second],
    });

    // A scratch chat's draft keeps what the device saved of it as it came.
    const draft = {
      key: scratch,
      text: 'Plan the release',
      scratch: { computerId: 'desktop', createdAt: 120, later: { kept: true } },
      updatedAt: 130,
    };
    await write(2, draft);
    expect(await read(2)).toEqual({ id: store.id, revision: 3, drafts: [draft] });

    // A draft sent elsewhere is cleared, without its text.
    const cleared = { key: chat, updatedAt: 240, cleared: true };
    expect(await write(3, { ...second, ...cleared, base: 200 })).toEqual({
      id: store.id,
      revision: 4,
      drafts: [cleared],
    });
    expect((await read(0)).drafts).toEqual([cleared, draft]);
  });

  it('remember a cleared draft for a month, and keep the store through a restart', async () => {
    const r = await relay();
    cleanup.push(() => rmSync(r.directory, { recursive: true, force: true }));
    const store = (await r.call('GET', 'state/revision')).body.drafts;
    await r.call('POST', 'drafts/write', {
      since: 0,
      drafts: [
        { key: chat, updatedAt: 100, cleared: true },
        { key: scratch, text: 'Kept as long as it is a draft', updatedAt: 100 },
      ],
    });
    r.advance(clearedKept - 1000);
    expect((await r.call('POST', 'drafts/read', { since: 0 })).body.drafts).toHaveLength(2);
    r.advance(2 * 60 * 60 * 1000);
    expect((await r.call('POST', 'drafts/read', { since: 0 })).body).toEqual({
      id: store.id,
      revision: 1,
      drafts: [{ key: scratch, text: 'Kept as long as it is a draft', updatedAt: 100 }],
    });

    await r.close();
    const again = await relay(r.directory);
    expect((await again.call('GET', 'state/revision')).body.drafts).toEqual({
      id: store.id,
      revision: 1,
    });
    expect((await again.call('POST', 'drafts/read', { since: 0 })).body.drafts).toEqual([
      { key: scratch, text: 'Kept as long as it is a draft', updatedAt: 100 },
    ]);
  });

  it('set an unreadable file aside and start a store of another id', async () => {
    const directory = mkdtempSync(join(tmpdir(), 'agent-studio-drafts-'));
    cleanup.push(() => rmSync(directory, { recursive: true, force: true }));
    writeFileSync(join(directory, 'drafts.json'), '{damaged');
    const r = await relay(directory);
    expect((await r.call('GET', 'state/revision')).body.drafts).toEqual({
      id: expect.any(String),
      revision: 0,
    });
    expect(readdirSync(directory).filter((name) => name.startsWith('drafts-unreadable-'))).toEqual([
      expect.stringMatching(/^drafts-unreadable-\d+\.json$/),
    ]);
  });

  it('refuse drafts of other keys', async () => {
    const r = await relay();
    cleanup.push(() => rmSync(r.directory, { recursive: true, force: true }));
    for (const key of ['folder:desktop/a', 'chat:not-a-chat', `other:${crypto.randomUUID()}`]) {
      const refused = await r.call('POST', 'drafts/write', {
        since: 0,
        drafts: [{ key, text: 'x', updatedAt: 1 }],
      });
      expect(refused.status).toBe(400);
    }
    expect((await r.call('POST', 'drafts/read', { since: 0 })).body.drafts).toEqual([]);
  });
});
