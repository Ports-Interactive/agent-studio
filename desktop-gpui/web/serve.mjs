import { createServer } from 'node:http';
import { createServer as secureServer } from 'node:https';
import { readFileSync, createReadStream, statSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { headers, policies } from '../surfaces/assets.mjs';

const frames = await policies();
const root = fileURLToPath(new URL('../target/web/', import.meta.url));
const types = {
  '.ttf': 'font/ttf',
  '.otf': 'font/otf',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
  '.html': 'text/html; charset=utf-8',
  '.webmanifest': 'application/manifest+json',
  '.png': 'image/png',
};
function serve(req, res, base) {
  const path = req.url.split('?', 1)[0];
  const file = path === base ? 'index.html' : path.slice(base.length);
  const mime = types[extname(file)];
  if (
    !path.startsWith(base) ||
    !['GET', 'HEAD'].includes(req.method) ||
    !/^[\w.-]+$/.test(file) ||
    !mime
  )
    return res.writeHead(404).end();
  const gzip =
    /\.(js|wasm|ttf|otf)$/.test(file) &&
    /(^|,)\s*gzip\s*(,|$)/i.test(req.headers['accept-encoding'] ?? '');
  const source = join(root, file + (gzip ? '.gz' : ''));
  const stat = statSync(source, { throwIfNoEntry: false });
  if (!stat?.isFile()) return res.writeHead(404).end();
  res.writeHead(200, {
    'Content-Type': mime,
    'Content-Length': stat.size,
    'Cache-Control': 'no-cache',
    'X-Content-Type-Options': 'nosniff',
    ...headers(file, frames),
    Vary: 'Accept-Encoding',
    ...(gzip ? { 'Content-Encoding': 'gzip' } : {}),
  });
  if (req.method === 'HEAD') return res.end();
  createReadStream(source)
    .on('error', () => res.destroy())
    .pipe(res);
}

export async function listen(port = 0, host = '127.0.0.1', tls, base = '/') {
  if (!/^\/(?:[\w.-]+\/)*$/.test(base) || /\/\.{1,2}\//.test(base))
    throw Error('Supply a path such as /gpui/.');
  const handle = (req, res) => serve(req, res, base);
  const server = tls ? secureServer(tls, handle) : createServer(handle);
  await new Promise((ok, fail) => server.once('error', fail).listen(port, host, ok));
  return server;
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { GPUI_CERT, GPUI_KEY, GPUI_HOST, GPUI_PORT } = process.env;
  const tls =
    GPUI_CERT && GPUI_KEY
      ? { cert: readFileSync(GPUI_CERT), key: readFileSync(GPUI_KEY) }
      : undefined;
  const host = GPUI_HOST || '127.0.0.1';
  if (host !== '127.0.0.1' && !tls) throw Error('Use a trusted HTTPS certificate for a phone.');
  const base = process.env.GPUI_BASE || '/';
  const server = await listen(Number(GPUI_PORT ?? 4382), host, tls, base);
  console.log(`${tls ? 'https' : 'http'}://${host}:${server.address().port}${base}`);
}
