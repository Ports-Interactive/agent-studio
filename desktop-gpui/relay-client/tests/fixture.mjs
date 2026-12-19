// Real relay, entirely transient. No data folder, token, user profile or push service is inherited.
import { createRelay } from '../../../relay/server.ts';
import { randomBytes, randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { createServer, request } from 'node:http';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { once } from 'node:events';

const scratch = fileURLToPath(new URL('../target/', import.meta.url));
const loopback = '127.0.0.1';
const restoration = {
  'bad-session': 401,
  'denied-session': 403,
  'slow-session': 408,
  'early-session': 425,
  'busy-session': 429,
  'unavailable-session': 503,
  'proxy-session': 502,
  'legacy-offline': 404,
  'legacy-session': 404,
};

async function listen(server, port = 0) {
  server.listen(port, loopback);
  await once(server, 'listening');
  return server.address().port;
}

async function close(server) {
  if (!server?.listening) return;
  const closed = once(server, 'close');
  server.close();
  server.closeAllConnections();
  await closed;
}

// The GPUI static server can serve the WASM files through the same origin as the API. Forward
// Host and Origin unchanged so that browser-session pairing keeps all the real origin checks.
export async function fixture({ serve, answer = 1, initiallyOffline = false, webServer, publicObserver } = {}) {
  mkdirSync(scratch, { recursive: true });
  const directory = mkdtempSync(join(scratch, 'isolated-'));
  let active = directory;
  let clockOffset = 0;
  let other;
  let savedDrafts;
  const key = randomBytes(32).toString('hex');
  const api = () =>
    createRelay({
      directory: active,
      now: () => Date.now() + clockOffset,
      token: key,
      pushSender: async () => {
        throw new Error('This test must never notify a real device.');
      },
      limits: { answer },
    });
  let backend = api();
  let port = await listen(backend);
  let offline = initiallyOffline;
  let fault = '';
  let pauseMeta;
  let runs;
  let signIns;
  let methods;
  let contextChecks;
  const counts = new Map();
  const gateway = webServer ?? createServer();
  gateway.on('request', async (req, res) => {
    if (!req.url.startsWith('/v1/') && serve) {
      if (publicObserver && req.method === 'GET') {
        const path = req.url.split('?', 1)[0];
        const writeHead = res.writeHead;
        res.writeHead = function (status, headers, ...rest) {
          if (status === 200) {
            const size = Number(headers?.['Content-Length']);
            res.once('finish', () => publicObserver(path, size));
          }
          return writeHead.call(this, status, headers, ...rest);
        };
      }
      return serve(req, res);
    }
    const route = req.method + ' ' + req.url.split('?')[0];
    counts.set(route, (counts.get(route) ?? 0) + 1);
    let dropPage = false;
    if (
      pauseMeta &&
      !pauseMeta.pending &&
      route === pauseMeta.route &&
      Boolean(req.headers['user-agent']?.includes('Mozilla')) === pauseMeta.web &&
      pauseMeta.skip-- === 0
    ) {
      const held = pauseMeta;
      held.pending = true;
      res.once('finish', () => {
        held.status = res.statusCode;
      });
      await held.resume;
      dropPage = held.dropPage;
    }
    if (offline) return res.writeHead(503, { 'Content-Type': 'application/json' }).end('{}');
    if (
      route === 'GET /v1/state/revision' &&
      ['interrupted-session', 'broken-rejection'].includes(fault)
    )
      return res
        .writeHead(fault === 'broken-rejection' ? 401 : 200, {
          'Content-Length': 64,
          Connection: 'close',
        })
        .end('{');
    if (route === 'GET /v1/state/revision' && Object.hasOwn(restoration, fault))
      return res
        .writeHead(restoration[fault])
        .end(fault === 'proxy-session' ? '<html>Retry</html>' : '{}');
    if (route === 'GET /v1/state' && fault === 'legacy-offline')
      return res.writeHead(503).end('{}');
    if (req.url.startsWith('/v1/workspace-admin')) {
      if (fault === 'no-administration') return res.writeHead(404).end('{}');
      if (fault === 'administration-unavailable') return res.writeHead(503).end('{}');
    }
    if (
      (fault === 'fail-workflow' && route.startsWith('PUT /v1/workflows/')) ||
      (fault?.startsWith('fail-workflow:') &&
        route === 'PUT /v1/workflows/' + fault.slice('fail-workflow:'.length))
    ) {
      fault = '';
      return res.writeHead(503).end('{}');
    }
    if (fault === 'old-storage' && /^\S+ \/v1\/(?:images|drafts)\//.test(route))
      return res.writeHead(404).end('{}');
    if (
      fault === 'refuse-picture-cache' &&
      (route.startsWith('PUT /v1/images/') || route === 'POST /v1/state/patch')
    )
      return res.writeHead(503).end('{}');
    if (fault === 'legacy' && route === 'GET /v1/state/manifest')
      return res.writeHead(404).end('{}');
    if (fault === 'legacy-settings' && route === 'GET /v1/state/meta')
      return res.writeHead(404).end('{}');
    if (fault === 'hold-sync' && route === 'GET /v1/state/manifest')
      return res.writeHead(503).end('{}');
    let posted;
    let loseReply = false;
    if (fault === 'lose-claim' && route === 'GET /v1/jobs') {
      fault = '';
      loseReply = true;
    }
    let delaySteer;
    if (
      (runs ||
        signIns ||
        methods ||
        contextChecks ||
        fault === 'lose-login' ||
        pauseMeta?.route === 'steer-response' ||
        pauseMeta?.route === 'screen-list-response') &&
      route === 'POST /v1/jobs'
    ) {
      // Instrument only explicitly opted-in synthetic job tests. Keep run
      // identifiers so background discovery cannot consume a failure intended
      // for Run, without retaining any request or response content.
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      posted = Buffer.concat(chunks);
      const { method, id, args } = JSON.parse(posted);
      methods?.push(method);
      if (contextChecks && method === 'context' && args?.op === 'checkContextChange') {
        const check = contextChecks;
        check.attempts++;
        if (args.connectionId !== check.target || Object.hasOwn(args, 'model'))
          check.wrongTarget = true;
        if (check.attempts === 1) {
          // Simulate a pre-extension peer on the first check. Change a
          // single byte of the operation, preserving the request length.
          // The inherited 1.x command now handles this actual relay job.
          const key = '"op":"checkContextChange"';
          const offset = posted.indexOf(key);
          if (offset < 0) throw Error('Missing synthetic context operation');
          posted[offset + key.indexOf('check')] = 0x78;
        }
      }
      if (
        method === 'steer' &&
        pauseMeta?.route === 'steer-response' &&
        !pauseMeta.pending &&
        req.headers['user-agent']?.includes('Mozilla')
      ) {
        delaySteer = pauseMeta;
        delaySteer.pending = true;
        res.once('finish', () => {
          delaySteer.status = res.statusCode;
        });
      }
      if (
        method === 'screens' &&
        pauseMeta?.route === 'screen-list-response' &&
        req.headers['user-agent']?.includes('Mozilla') &&
        args?.request?.op === 'list'
      ) {
        pauseMeta.job = id;
      }
      if (method === 'signIn') signIns?.push(id);
      if (method === 'signIn' && fault === 'lose-login') {
        fault = '';
        loseReply = true;
      }
      if (runs && method === 'run') {
        runs.push(id);
        if (fault === 'reject-run') {
          fault = '';
          return res.writeHead(503).end('{}');
        }
        if (fault === 'lose-run') {
          fault = '';
          loseReply = true;
        }
      }
    }
    if (route.startsWith('POST /v1/jobs/') && route.endsWith('/cancel')) {
      if (fault === 'reject-cancel') {
        fault = '';
        return res.writeHead(503).end('{}');
      }
      if (fault === 'lose-cancel') {
        fault = '';
        loseReply = true;
      }
    }
    if (fault === 'conflict' && route === 'POST /v1/state/patch') {
      fault = '';
      // Another local writer advances the real relay's revision while a patch is in flight.
      const options = {
        headers: {
          authorization: 'Bearer ' + key,
          'Content-Type': 'application/json',
          'x-environment-id': randomUUID(),
        },
      };
      const base = 'http://' + loopback + ':' + port + '/v1/state/';
      const { revision } = await (await fetch(base + 'revision', options)).json();
      const saved = await fetch(base + 'patch', {
        ...options,
        method: 'POST',
        body: JSON.stringify({ revision }),
      });
      if (!saved.ok) return res.writeHead(503).end('{}');
      await saved.arrayBuffer();
    }
    if (
      fault === 'corrupt-picture' &&
      route.startsWith('GET /v1/images/') &&
      req.headers['user-agent']?.includes('Mozilla')
    )
      return res
        .writeHead(200, { 'content-type': 'image/png', 'cache-control': 'no-store' })
        .end(readFileSync(new URL('../../../static/icons/icon-512.png', import.meta.url)));
    if (fault === 'missing-image' && route.startsWith('GET /v1/images/'))
      return res.writeHead(404).end('{}');
    const upstream = request(
      {
        hostname: loopback,
        port,
        path: req.url,
        headers: req.headers,
        method: req.method,
        agent: false,
      },
      (response) => {
        if (
          response.statusCode === 200 &&
          route === 'GET /v1/state/revision' &&
          (fault === 'changed-instance' || fault === 'old-storage')
        ) {
          const replace = fault === 'changed-instance';
          if (replace) fault = '';
          let body = '';
          response.setEncoding('utf-8');
          response.on('data', (chunk) => {
            body += chunk;
          });
          response.on('end', () => {
            const data = JSON.parse(body);
            if (replace) data.instanceId = randomUUID();
            else {
              delete data.images;
              delete data.drafts;
            }
            res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(data));
          });
          return;
        }
        if (
          pauseMeta?.job &&
          !pauseMeta.pending &&
          response.statusCode === 200 &&
          route === 'GET /v1/jobs/' + pauseMeta.job &&
          req.headers['user-agent']?.includes('Mozilla')
        ) {
          const held = pauseMeta;
          const chunks = [];
          response.on('data', (chunk) => chunks.push(chunk));
          response.on('end', async () => {
            const body = Buffer.concat(chunks);
            if (JSON.parse(body).status === 'complete') {
              held.pending = true;
              await held.resume;
            }
            res.writeHead(response.statusCode, response.headers).end(body);
          });
          return;
        }
        if (
          loseReply ||
          (fault === 'lose-draft' && route === 'POST /v1/drafts/write') ||
          (fault === 'lose-workflow' && route.startsWith('PUT /v1/workflows/'))
        ) {
          fault = '';
          response.resume();
          response.on('end', () => res.writeHead(503).end('{}'));
          return;
        }
        if ((fault === 'omit-chat' || dropPage) && route === 'POST /v1/state/chats') {
          if (fault === 'omit-chat') fault = '';
          let body = '';
          response.setEncoding('utf-8');
          response.on('data', (chunk) => {
            body += chunk;
          });
          response.on('end', () =>
            res.writeHead(200).end(JSON.stringify({ ...JSON.parse(body), chats: [] })),
          );
          return;
        }
        const forward = () => {
          res.writeHead(response.statusCode, response.headers);
          response.pipe(res);
        };
        if (delaySteer) delaySteer.resume.then(forward);
        else forward();
      },
    );
    upstream.on('error', () => {
      if (!res.headersSent) res.writeHead(503);
      res.end();
    });
    if (posted) upstream.end(posted);
    else req.pipe(upstream);
  });
  const origin =
    'http://' +
    loopback +
    ':' +
    (gateway.listening ? gateway.address().port : await listen(gateway));
  function pause(web, route, skip = 0) {
    if (pauseMeta) throw new Error('A test request is already held');
    const { promise, resolve } = Promise.withResolvers();
    const held = {
      web,
      route,
      skip,
      dropPage: false,
      status: undefined,
      pending: false,
      resume: promise,
      release() {
        if (pauseMeta === held) pauseMeta = undefined;
        resolve();
      },
    };
    pauseMeta = held;
    return held;
  }
  return {
    origin,
    key,
    counts,
    get offline() {
      return offline;
    },
    set offline(value) {
      offline = value;
    },
    set fault(value) {
      fault = value;
    },
    observeRuns() {
      runs = [];
      return runs;
    },
    observeMethods() {
      methods = [];
      return methods;
    },
    legacyContextOnce(target) {
      contextChecks = { target, attempts: 0, wrongTarget: false };
      return contextChecks;
    },
    observeSignIns() {
      signIns = [];
      return signIns;
    },
    // Advance only this disposable relay's injectable clock. GPUI,
    // Playwright and the synthetic host continue to use normal timers.
    advance(milliseconds) {
      if (!Number.isSafeInteger(milliseconds) || milliseconds < 0) throw Error('Invalid advance');
      clockOffset += milliseconds;
    },
    // Stop a single targeted poll without blocking the other client or the
    // relay worker. A test can now queue a save against the previous revision.
    pauseMetadata(web, endpoint = 'meta', skip = 0) {
      if (!['meta', 'revision', 'chats', 'patch'].includes(endpoint))
        throw new Error('Unexpected probe route');
      const method = ['chats', 'patch'].includes(endpoint) ? 'POST' : 'GET';
      return pause(web, method + ' /v1/state/' + endpoint, skip);
    },
    // Pause the first completed list reply without delaying sign-out.
    pauseScreenList() {
      return pause(true, 'screen-list-response');
    },
    // Let the desktop consume and finish the job. Hold only the response
    // to the viewer's steering POST, leaving its run stream and sync live.
    pauseSteerResponse() {
      return pause(true, 'steer-response');
    },
    pauseLogin(web, method, id) {
      if (method === 'submit') return pause(web, 'POST /v1/jobs');
      if (method === 'claim') return pause(web, 'GET /v1/jobs');
      if (!/^[0-9a-f-]{36}$/.test(id)) throw Error('Expected a test job id');
      if (method === 'update') return pause(web, 'PUT /v1/jobs/' + id);
      if (method === 'read') return pause(web, 'GET /v1/jobs/' + id);
      if (method === 'cancel') return pause(web, 'POST /v1/jobs/' + id + '/cancel');
      throw Error('Unexpected login request');
    },
    async restart() {
      await close(backend);
      backend = api();
      port = await listen(backend);
    },
    // Exercise the 1.x store's own on-disk recovery path. Only a fresh
    // fixture owner's draft file can be selected, never an input path.
    snapshotDrafts() {
      if (active !== directory) throw Error('Unexpected test workspace');
      savedDrafts = readFileSync(join(directory, 'drafts.json'));
    },
    async resetDrafts(mode) {
      if (
        active !== directory ||
        dirname(resolve(directory)) !== resolve(scratch) ||
        !(mode === 'empty' || (mode === 'backup' && savedDrafts))
      ) {
        throw Error('Expected a synthetic draft snapshot');
      }
      await close(backend);
      const file = join(directory, 'drafts.json');
      renameSync(file, join(directory, 'drafts-' + randomUUID() + '.json'));
      if (mode === 'backup') writeFileSync(file, savedDrafts, { flag: 'wx', mode: 0o600 });
      backend = api();
      port = await listen(backend);
    },
    // Keep the public origin and synthetic key fixed. A new relay directory
    // must produce a distinct server identity, even for the owner workspace.
    async replacement(enabled) {
      if (enabled) other ??= mkdtempSync(join(scratch, 'isolated-'));
      active = enabled ? other : directory;
      await this.restart();
    },
    async close() {
      pauseMeta?.release();
      await close(gateway);
      await close(backend);
      for (const dir of [directory, other].filter(Boolean)) {
        if (dirname(resolve(dir)) !== resolve(scratch) || !basename(dir).startsWith('isolated-')) {
          throw new Error('Unexpected relay fixture directory');
        }
        rmSync(dir, { recursive: true, force: true });
      }
    },
  };
}

// The same static file handler and gzip mode as the GPUI smoke test. Import from a test
// script and call close() in finally. No proxy process or named workspace is left behind.
export async function pwaFixture(options = {}) {
  const { listen } = await import('../../web/serve.mjs');
  const webServer = await listen(0, loopback);
  try {
    const [serve] = webServer.listeners('request');
    webServer.removeListener('request', serve);
    return await fixture({ ...options, serve, webServer });
  } catch (error) {
    await close(webServer);
    throw error;
  }
}

// Multicomputer fixtures can post a synthetic fleet/chat, send a heartbeat or accept a
// job. Always target the temporary relay created above, with an ephemeral device id.
export function testDevice(relay, environment = randomUUID(), key = relay.key) {
  const { origin } = relay;
  if (new URL(origin).hostname !== loopback) throw new Error('A test device runs on loopback only');
  const call = async (path, body, method = body === undefined ? 'GET' : 'POST') => {
    if (!/^v1\/[a-zA-Z0-9_/-]+$/.test(path)) throw new Error('Expected a v1 route');
    const response = await fetch(origin + '/' + path, {
      method,
      redirect: 'error',
      headers: {
        // Test drivers may park for the full duration of a provider or restart.
        // Do not reuse their idle sockets at the relay's keep-alive boundary.
        connection: 'close',
        authorization: 'Bearer ' + key,
        'content-type': 'application/json',
        'x-environment-id': environment,
        'x-studio-images': '1',
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) throw new Error('Test relay request failed (' + response.status + ')');
    return response.json();
  };
  return { environment, call };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (!process.argv.includes('--pipe') || process.stdout.isTTY)
    throw new Error('Run this fixture through the automated checks.');
  // Only communicate with the parent test process over its private pipe.
  const relay = await fixture();
  const write = (response) => process.stdout.write(JSON.stringify(response) + '\n');
  write({ origin: relay.origin, key: relay.key });
  const { createInterface } = await import('node:readline');
  const input = createInterface({ input: process.stdin });
  let restoring;
  try {
    for await (const line of input) {
      if (line === 'close') break;
      if (
        Object.hasOwn(restoration, line) ||
        ['interrupted-session', 'broken-rejection'].includes(line)
      )
        relay.fault = line;
      if (line === 'hold-restore') restoring = relay.pauseMetadata(false, 'revision');
      if (line === 'restoring') {
        write(Boolean(restoring?.pending));
        continue;
      }
      if (line === 'release-restore') {
        restoring?.release();
        restoring = undefined;
      }
      if (line === 'restart') await relay.restart();
      if (line === 'backup-drafts') relay.snapshotDrafts();
      if (line === 'rollback-drafts') await relay.resetDrafts('backup');
      if (line === 'replace-drafts') await relay.resetDrafts('empty');
      if (line === 'replace') await relay.replacement(true);
      if (line === 'original') await relay.replacement(false);
      if (line === 'offline') relay.offline = true;
      if (line === 'online') relay.offline = false;
      if (
        [
          'legacy',
          'legacy-settings',
          'conflict',
          'lose-draft',
          'omit-chat',
          'old-storage',
        ].includes(line)
      )
        relay.fault = line;
      if (
        line === 'lose-workflow' ||
        line === 'fail-workflow' ||
        /^fail-workflow:[0-9a-f-]{36}$/i.test(line)
      )
        relay.fault = line;
      if (['lose-login', 'reject-cancel', 'lose-cancel'].includes(line)) relay.fault = line;
      if (['no-administration', 'administration-unavailable', 'normal'].includes(line))
        relay.fault = line;
      if (line === 'reset') relay.counts.clear();
      write(Object.fromEntries(relay.counts));
    }
  } finally {
    input.close();
    await relay.close();
  }
}
