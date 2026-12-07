import { expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { runInNewContext } from 'node:vm';

const origin = 'https://studio.example.com';
const path = (request: string | { url: string }) =>
  typeof request === 'string' ? request : new URL(request.url).pathname;

/** A browser's caches and network, shared by the versions of the worker it installs. */
function browser() {
  const stores = new Map<string, Map<string, Response>>();
  const network = vi.fn(async (request: string | { url: string }) => new Response(path(request)));
  const open = async (name: string) => {
    const store = stores.get(name) ?? new Map<string, Response>();
    stores.set(name, store);
    return {
      addAll: async (paths: string[]) => {
        for (const each of paths) store.set(each, await network(each));
      },
      put: async (key: string, response: Response) => void store.set(key, response),
      match: async (key: string) => store.get(key)?.clone(),
    };
  };
  const caches = {
    open,
    keys: async () => [...stores.keys()],
    delete: async (name: string) => stores.delete(name),
    match: async (key: string) =>
      [...stores.values()].find((store) => store.has(key))?.get(key)?.clone(),
  };
  async function install(version: string, build: string[]) {
    const listeners: Record<string, (event: any) => void> = {};
    const source = readFileSync('src/service-worker.ts', 'utf8').replace(
      /^import [^;]*;\r?$/gm,
      '',
    );
    runInNewContext(stripTypeScriptTypes(source), {
      self: {
        addEventListener: (name: string, callback: (event: any) => void) =>
          (listeners[name] = callback),
        location: { origin },
        clients: { claim: async () => {} },
      },
      build,
      files: ['/favicon.svg'],
      version,
      caches,
      fetch: network,
      URL,
    });
    const settle = async (name: string, event: object = {}) => {
      const waits: Promise<unknown>[] = [];
      let answer: Promise<Response> | undefined;
      listeners[name]({
        ...event,
        waitUntil: (value: Promise<unknown>) => waits.push(value),
        respondWith: (value: Promise<Response>) => (answer = value),
      });
      const response = await answer;
      await Promise.all(waits);
      return response;
    };
    await settle('install');
    await settle('activate');
    network.mockClear();
    return {
      kept: () => [...stores.get(`agent-studio-shell-${version}`)!.keys()],
      get: (file: string) =>
        settle('fetch', { request: { method: 'GET', url: `${origin}${file}` } }),
    };
  }
  return { install, network };
}

const geist = '/_app/immutable/assets/geist-latin-wght-normal.aa.woff2';
const mono = '/_app/immutable/assets/geist-mono-latin-wght-normal.bb.woff2';
const inter = '/_app/immutable/assets/inter-latin-wght-normal.cc.woff2';
const serif = '/_app/immutable/assets/source-serif-4-latin-wght-normal.dd.woff2';
const script = '/_app/immutable/entry/start.js';

it('installs with the app and its own fonts, and keeps another font once it is used', async () => {
  const { install, network } = browser();
  const first = await install('1', [script, geist, mono, inter, serif]);
  expect(first.kept().sort()).toEqual(['/', script, geist, mono, '/favicon.svg'].sort());

  expect(await (await first.get(inter))!.text()).toBe(inter);
  expect(await (await first.get(inter))!.text()).toBe(inter);
  expect(network).toHaveBeenCalledOnce();
  expect(first.kept()).toContain(inter);
  expect(first.kept()).not.toContain(serif);
  // Anything that is not the app's goes to the network by itself.
  expect(await first.get('/v1/state')).toBeUndefined();

  // The next version keeps the font in use without reading it again.
  const second = await install('2', [script, geist, mono, inter, serif]);
  expect(second.kept()).toContain(inter);
  expect(second.kept()).not.toContain(serif);
  expect(await (await second.get(inter))!.text()).toBe(inter);
  expect(network).not.toHaveBeenCalled();
});

it('shows a font the network could not give as missing, and asks for it again', async () => {
  const { install, network } = browser();
  const worker = await install('1', [script, inter]);
  network.mockResolvedValueOnce(new Response('', { status: 503 }));
  expect((await worker.get(inter))!.status).toBe(503);
  expect(worker.kept()).not.toContain(inter);
  expect((await worker.get(inter))!.status).toBe(200);
  expect(worker.kept()).toContain(inter);
});
