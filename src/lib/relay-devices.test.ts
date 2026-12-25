// The phones and browsers signed in to a workspace, as its computers list them in Settings, and the
// switch there for whether they are told of chats (relay/devices.ts, relay/push.ts).
import { createECDH, randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, expect, it, vi } from 'vitest';
import { deviceOf, signedInDevices } from '../../relay/devices';
import { createRelay } from '../../relay/server';

const cleanup: (() => Promise<void> | void)[] = [];
afterEach(async () => {
  for (const close of cleanup.splice(0)) await close();
});
function folder() {
  const directory = mkdtempSync(join(tmpdir(), 'studio-devices-'));
  cleanup.push(() => rmSync(directory, { recursive: true, force: true }));
  return directory;
}
const iPhone =
  'Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Mobile/15E148 Safari/604.1';
const laptop =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0 Safari/537.36';

it('tells what a browser runs on', () => {
  expect(deviceOf(iPhone)).toEqual({ kind: 'phone', name: 'iPhone' });
  expect(deviceOf('Mozilla/5.0 (Linux; Android 16; Pixel 10) Chrome/146 Mobile Safari')).toEqual({
    kind: 'phone',
    name: 'Android phone',
  });
  expect(deviceOf('Mozilla/5.0 (Linux; Android 16; Tab) Chrome/146 Safari').kind).toBe('tablet');
  expect(deviceOf(laptop)).toEqual({ kind: 'computer', name: 'Browser on Windows' });
  expect(deviceOf()).toEqual({ kind: 'computer', name: 'Browser' });
});

it('lists those still signed in, the one last here first, also after a restart', () => {
  const directory = folder();
  let time = 1_000_000;
  const active = new Set(['phone', 'laptop']);
  const open = () =>
    signedInDevices({ directory, now: () => time, sessionActive: (id) => active.has(id) });
  const devices = open();
  devices.seen('laptop', laptop);
  time += 1000;
  devices.seen('phone', iPhone);
  expect(devices.list().map((device) => device.session)).toEqual(['phone', 'laptop']);
  // An open page asks all the time, which is written down once in a while.
  const file = join(directory, 'browser-devices.json');
  const written = readFileSync(file, 'utf8');
  time += 1000;
  devices.seen('laptop', laptop);
  expect(readFileSync(file, 'utf8')).toBe(written);
  time += 5 * 60_000;
  devices.seen('laptop', laptop);
  const again = open().list();
  expect(again.map(({ session, seen }) => [session, seen])).toEqual([
    ['laptop', time],
    ['phone', 1_001_000],
  ]);
  active.delete('phone');
  expect(open().list()).toHaveLength(1);
  writeFileSync(file, 'not a list');
  expect(open().list()).toEqual([]);
});

it('says to a computer who is signed in and holds their alerts back', async () => {
  const directory = folder();
  const token = 'synthetic-devices-workspace-pairing-key';
  const send = vi.fn(async (_subscription: unknown, _payload: string) => {});
  const server = createRelay({ directory, token, pushSender: send });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  cleanup.unshift(async () => {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
  });
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const computer = { authorization: `Bearer ${token}`, 'x-environment-id': crypto.randomUUID() };
  const actor = crypto.randomUUID();
  const pair = await fetch(url + '/v1/browser-session', {
    method: 'POST',
    headers: { origin: url },
    body: JSON.stringify({ token, environmentId: actor }),
  });
  const phone = {
    cookie: pair.headers.get('set-cookie')!.split(';')[0],
    origin: url,
    'x-environment-id': actor,
    'user-agent': iPhone,
  };
  const ask = async (
    headers: Record<string, string>,
    method: string,
    path: string,
    body?: object,
  ) => {
    const sent = body && JSON.stringify(body);
    const answer = await fetch(url + path, { method, headers, body: sent });
    return { status: answer.status, body: await answer.json() };
  };
  expect((await ask(computer, 'GET', '/v1/devices')).body).toEqual({ alerts: true, devices: [] });
  const key = createECDH('prime256v1');
  key.generateKeys();
  await ask(phone, 'PUT', '/v1/push', {
    endpoint: `https://fcm.googleapis.com/fcm/send/${crypto.randomUUID()}`,
    keys: {
      p256dh: key.getPublicKey().toString('base64url'),
      auth: randomBytes(16).toString('base64url'),
    },
  });
  const listed = await ask(computer, 'GET', '/v1/devices');
  expect(listed.body.alerts).toBe(true);
  expect(listed.body.devices).toEqual([
    {
      id: expect.stringMatching(/^[a-f0-9]{16}$/),
      kind: 'phone',
      name: 'iPhone',
      seen: expect.any(Number),
      alerts: true,
    },
  ]);

  const off = await ask(computer, 'PUT', '/v1/devices/alerts', { on: false });
  expect([off.status, off.body.alerts]).toEqual([200, false]);
  expect((await ask(phone, 'GET', '/v1/push')).body).toMatchObject({ enabled: true, muted: true });
  // A test its user asks for on the phone still comes.
  await ask(phone, 'POST', '/v1/push/test');
  await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(1));
  const on = await ask(computer, 'PUT', '/v1/devices/alerts', { on: true });
  expect(on.body.alerts).toBe(true);
  expect((await ask(phone, 'GET', '/v1/push')).body.muted).toBeUndefined();
  expect((await ask(computer, 'PUT', '/v1/devices/alerts', { on: 'no' })).status).toBe(400);
  expect((await ask(computer, 'DELETE', '/v1/devices')).status).toBe(405);
});
