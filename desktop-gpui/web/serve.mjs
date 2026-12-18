import { createServer } from 'node:http';
import { createServer as secureServer } from 'node:https';
import { readFileSync, createReadStream, statSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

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
function serve(req, res) {
  const path = req.url.split('?', 1)[0];
  const file = path === '/' ? 'index.html' : path.slice(1);
  const mime = types[extname(file)];
  if (
    !path.startsWith('/') ||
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
    Vary: 'Accept-Encoding',
    ...(gzip ? { 'Content-Encoding': 'gzip' } : {}),
  });
  if (req.method === 'HEAD') return res.end();
  createReadStream(source)
    .on('error', () => res.destroy())
    .pipe(res);
}

export async function listen(port = 0, host = '127.0.0.1', tls) {
  const server = tls ? secureServer(tls, serve) : createServer(serve);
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
  const server = await listen(Number(GPUI_PORT ?? 4382), host, tls);
  console.log(`${tls ? 'https' : 'http'}://${host}:${server.address().port}/`);
}
