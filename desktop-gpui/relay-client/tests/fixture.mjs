// Real relay, entirely transient. No data folder, token, user profile or push service is inherited.
import {createRelay} from '../../../relay/server.ts';
import {randomBytes} from 'node:crypto';
import {mkdtempSync, rmSync, mkdirSync} from 'node:fs';
import {createServer, request} from 'node:http';
import {basename, dirname, join, resolve} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {once} from 'node:events';

const scratch = fileURLToPath(new URL('../target/', import.meta.url));
const loopback = '127.0.0.1';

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
export async function fixture({serve, answer = 1, initiallyOffline = false} = {}) {
  mkdirSync(scratch, {recursive:true});
  const directory = mkdtempSync(join(scratch,'isolated-'));
  const key = randomBytes(32).toString('hex');
  const api = () => createRelay({
    directory,
    token:key,
    pushSender:async () => {throw new Error('This test must never notify a real device.')},
    limits:{answer},
  });
  let backend = api();
  let port = await listen(backend);
  let offline = initiallyOffline;
  const counts = new Map();
  const gateway = createServer((req,res) => {
    if (!req.url.startsWith('/v1/') && serve) return serve(req,res);
    const route = req.method + ' ' + req.url.split('?')[0];
    counts.set(route, (counts.get(route) ?? 0)+1);
    if (offline) return res.writeHead(503, {'Content-Type':'application/json'}).end('{}');
    const upstream = request({
      hostname:loopback, port, path:req.url, headers:req.headers, method:req.method,
      agent:false,
    }, response => {
      res.writeHead(response.statusCode,response.headers);
      response.pipe(res);
    });
    upstream.on('error', () => {
      if (!res.headersSent) res.writeHead(503);
      res.end();
    });
    req.pipe(upstream);
  });
  const origin = 'http://' + loopback + ':' + await listen(gateway);
  return {
    origin, key, counts,
    get offline(){return offline},
    set offline(value){offline=value},
    async restart(){
      await close(backend);
      backend = api();
      port = await listen(backend);
    },
    async close(){
      await close(gateway);
      await close(backend);
      if (dirname(resolve(directory)) !== resolve(scratch) || !basename(directory).startsWith('isolated-')) {
        throw new Error('Unexpected relay fixture directory');
      }
      rmSync(directory, {recursive:true,force:true});
    },
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  // Only communicate with the parent test process over its private pipe.
  const relay = await fixture();
  const write = response => process.stdout.write(JSON.stringify(response)+'\n');
  write({origin:relay.origin, key:relay.key});
  const {createInterface} = await import('node:readline');
  const input = createInterface({input:process.stdin});
  try {
    for await (const line of input) {
      if (line === 'close') break;
      if (line === 'restart') await relay.restart();
      if (line === 'offline') relay.offline = true;
      if (line === 'online') relay.offline = false;
      if (line === 'reset') relay.counts.clear();
      write(Object.fromEntries(relay.counts));
    }
  } finally {
    input.close();
    await relay.close();
  }
}
