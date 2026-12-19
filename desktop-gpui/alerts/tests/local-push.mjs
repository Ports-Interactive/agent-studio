// A real temporary 1.x relay with an in-process push sink. A provider-shaped
// address is solely a schema fixture. No network request, real key, push
// service, system notification or external credential is used by this sink.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { randomBytes, randomUUID } from 'node:crypto';
import { request } from 'node:http';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRelay } from '../../../relay/server.ts';
import { testDevice } from '../../relay-client/tests/fixture.mjs';

export const origin = 'https://viewer.invalid';
export const path = '/nested/gpui/';
export const code = 'synthetic-pairing-at-loopback-only';
const address = '127.0.0.1';
const root = fileURLToPath(new URL('../target/', import.meta.url));
const keyBytes = Buffer.alloc(65, 0);
keyBytes[0] = 4;

export async function localRelay({ realtime = false } = {}) {
  mkdirSync(root, { recursive: true });
  const directory = mkdtempSync(join(root, 'isolated-push-'));
  const token = randomBytes(32).toString('hex');
  const sent = [],
    rejected = [],
    endpoints = new Map(),
    failOnce = new Set(),
    gone = new Set();
  let time = realtime ? 0 : Date.now();
  const clock = () => (realtime ? Date.now() : 0) + time;
  const views = [];
  const relay = createRelay({
    directory,
    token,
    now: clock,
    pushSender: async (subscription, text, delivery) => {
      const phone = endpoints.get(subscription.endpoint);
      if (!phone || delivery.urgency !== 'high' || delivery.vapidDetails?.subject !== origin) {
        rejected.push('Unexpected notification destination or priority');
        throw Error('Invalid synthetic delivery');
      }
      if (gone.delete(phone)) throw Object.assign(Error('Simulated expiry'), { statusCode: 410 });
      if (failOnce.delete(phone))
        throw Object.assign(Error('Simulated outage'), { statusCode: 503 });
      sent.push({ phone, notice: JSON.parse(text) });
    },
  });
  if (realtime) {
    // Observe only the synthetic foreground lease. Never capture pairing
    // requests, cookies, provider data or general request bodies.
    relay.on('request', (request, response) => {
      if (request.method !== 'POST' || request.url !== '/v1/notification-view') return;
      const parts = [];
      request.on('data', (chunk) => parts.push(Buffer.from(chunk)));
      response.on('finish', () => {
        if (response.statusCode !== 200) return;
        try {
          const { viewId, revision, conversationId } = JSON.parse(
            Buffer.concat(parts).toString('utf8'),
          );
          views.push({ viewId, revision, conversationId });
        } catch {
          rejected.push('Invalid synthetic foreground lease');
        }
      });
    });
  }
  relay.listen(0, address);
  await once(relay, 'listening');
  const port = relay.address().port;
  const endpoint = 'http://' + address + ':' + port;
  const host = testDevice({ origin: endpoint, key: token });
  const device = (name) => {
    const endpoint = 'https://fixture.push.apple.com/never-send/' + randomUUID();
    endpoints.set(endpoint, name);
    return {
      endpoint,
      expirationTime: null,
      keys: {
        p256dh: keyBytes.toString('base64url'),
        auth: Buffer.alloc(16).toString('base64url'),
      },
    };
  };
  let revision = 0;
  const put = async (chats, remove = []) => {
    const state = await host.call('v1/state/patch', { revision, upsert: chats, remove });
    revision = state.revision;
  };
  const date = () => new Date(clock()).toISOString();
  const chat = (id, title, runId = randomUUID()) => ({
    id,
    title,
    createdAt: date(),
    updatedAt: date(),
    settings: { provider: 'codex', model: 'fixture', reasoning: 'medium', instructions: '' },
    messages: [
      {
        id: randomUUID(),
        runId,
        role: 'assistant',
        status: 'complete',
        createdAt: date(),
        blocks: [{ type: 'markdown', text: 'Completed **synthetic** work.' }],
      },
    ],
  });
  // Keep the real origin and HttpOnly cookie checks in 1.x. Only a new
  // disposable browser context visits this reserved name. A route never
  // continues to the Internet, including failures or unknown static paths.
  const serve = async (context, files, allow, observe = () => {}) => {
    await context.route('**/*', async (route) => {
      const req = route.request();
      const url = new URL(req.url());
      if (url.origin === origin) {
        if (url.pathname.startsWith(path)) {
          // Match complete static URLs including a build's module digest.
          const f = files.get((url.pathname.slice(path.length) || 'index.html') + url.search);
          if (f) return route.fulfill({ contentType: f[0], body: f[1] });
        }
        if (!url.search && allow.includes(url.pathname)) {
          try {
            const posted = req.postDataBuffer();
            const method = req.method();
            const pairing = url.pathname === '/v1/browser-session' && method === 'POST';
            const data = pairing ? JSON.parse(posted) : null;
            if (pairing && data.token === code) data.token = token;
            const content = pairing ? Buffer.from(JSON.stringify(data)) : posted;
            const headers = await req.allHeaders();
            if (headers.authorization) throw Error('Unexpected authorization');
            // Playwright's WebKit intercept runs before the network layer
            // attaches the HttpOnly cookie. Forward only the current, scoped
            // cookie of this fresh context to this loopback server.
            if (!headers.cookie && context.browser().browserType().name() === 'webkit') {
              const jar = await context.cookies(url.href);
              if (jar.length) {
                const [copy] = jar;
                if (
                  jar.length !== 1 ||
                  copy.domain !== url.hostname ||
                  copy.path !== '/v1' ||
                  !copy.httpOnly ||
                  !copy.secure
                ) {
                  throw Error('Unexpected cookie scope');
                }
                headers.cookie = copy.name + '=' + copy.value;
              }
            }
            for (const name of [
              'accept-encoding',
              'connection',
              'content-length',
              'transfer-encoding',
            ])
              delete headers[name];
            headers.host = url.host;
            if (content) headers['content-length'] = String(content.length);
            const result = await new Promise((resolve, reject) => {
              const bridge = request(
                { hostname: address, port, path: url.pathname, method, headers },
                (response) => {
                  const chunks = [];
                  response.on('data', (chunk) => chunks.push(chunk));
                  response.on('error', reject);
                  response.on('end', () =>
                    resolve({
                      status: response.statusCode,
                      headers: {
                        'Content-Type': 'application/json',
                        'Cache-Control': 'no-store',
                        ...(response.headers['set-cookie']
                          ? { 'Set-Cookie': response.headers['set-cookie'][0] }
                          : {}),
                      },
                      body: Buffer.concat(chunks),
                    }),
                  );
                },
              );
              bridge.on('error', reject);
              bridge.end(content);
            });
            // The Windows WebKit cookie inspector reports SameSite=None
            // even on Strict cookies. Validate the actual wire attributes.
            const issued = result.headers['Set-Cookie'];
            if (issued) {
              const attributes = issued
                .split(';')
                .slice(1)
                .map((x) => x.trim());
              if (
                !['HttpOnly', 'Secure', 'Path=/v1', 'SameSite=Strict'].every((x) =>
                  attributes.includes(x),
                )
              ) {
                throw Error('Invalid session cookie');
              }
            }
            observe(
              method + ' ' + url.pathname,
              result.status,
              url.pathname === '/v1/notification-view' ? JSON.parse(posted) : undefined,
            );
            return route.fulfill(result);
          } catch {
            rejected.push('Local proxy rejected a request');
            return route.abort();
          }
        }
      }
      const location =
        url.origin !== origin
          ? 'External request'
          : url.pathname.startsWith('/v1/')
            ? 'Unexpected v1 request ' +
              url.pathname
                .split('/')
                .slice(2, 4)
                .map((part) => (/^[a-z-]{1,20}$/.test(part) ? part : '#'))
                .join('/')
            : url.pathname.startsWith(path) &&
                /^[a-zA-Z._0-9-]+$/.test(url.pathname.slice(path.length))
              ? 'Unexpected local resource ' + url.pathname.slice(path.length)
              : 'Unknown local path';
      rejected.push(location);
      return route.abort();
    });
  };
  return {
    ...(realtime ? { origin: endpoint, key: token, views } : {}),
    sent,
    gone,
    failOnce,
    serve,
    device,
    chat,
    put,
    host,
    advance(ms) {
      assert(Number.isSafeInteger(ms) && ms > 0);
      time += ms;
    },
    async close() {
      const closed = once(relay, 'close');
      relay.close();
      relay.closeAllConnections();
      await closed;
      rmSync(directory, { recursive: true, force: true });
      assert.deepEqual(rejected, []);
    },
  };
}
