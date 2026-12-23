// 1.x's own page as its users have it, for the scenes of the whole window: built once for its
// sources into artifacts/page-1x, since a page built opens in a tenth of the time the development
// server takes to hand it over, and served as the app does.
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { cp, mkdir, readFile, readdir, rm, stat, writeFile } from 'node:fs/promises';
import { spawn } from 'node:child_process';
import { extname, join, resolve } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { createServer as createVite } from 'vite';
import {
  artifactPageHeaders,
  artifactPreviewHeaders,
  artifactPreviewHtml,
} from '../../relay/artifact-preview.ts';
import { samples } from './samples.mjs';

const repository = resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const built = join(repository, 'artifacts/page-1x');
/** What the page is made of. */
const SOURCES = [
  ...['src', 'static', 'relay/artifact-preview.ts', 'package-lock.json', 'CHANGELOG.md'],
  ...['svelte.config.js', 'vite.config.js'],
];

/** When each of the sources last changed, as one word. */
async function stamp() {
  const hash = createHash('sha256');
  const add = async (path) => {
    const { mtimeMs, size } = await stat(join(repository, path));
    hash.update(`${path} ${mtimeMs} ${size}\n`);
  };
  for (const source of SOURCES) {
    if (extname(source)) {
      await add(source);
      continue;
    }
    const inside = { recursive: true, withFileTypes: true };
    const found = (await readdir(join(repository, source), inside))
      .filter((entry) => entry.isFile())
      .map((entry) => join(entry.parentPath, entry.name).slice(repository.length + 1));
    for (const file of found.sort()) await add(file);
  }
  return hash.digest('hex');
}

/** Builds the page again when its sources changed since. */
async function build() {
  const now = await stamp();
  if ((await readFile(join(built, 'stamp'), 'utf8').catch(() => '')) === now) return;
  await new Promise((done, failed) => {
    const vite = [join(repository, 'node_modules/vite/bin/vite.js'), 'build'];
    const child = spawn(process.execPath, vite, { cwd: repository });
    let said = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (part) => (said += part));
    child.on('error', failed);
    child.on('close', (code) => (code ? failed(new Error(said)) : done()));
  });
  await rm(built, { recursive: true, force: true });
  await mkdir(built, { recursive: true });
  await cp(join(repository, 'build'), built, { recursive: true });
  await writeFile(join(built, 'stamp'), now);
}

const KINDS = {
  ...{ '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' },
  ...{ '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon' },
  ...{ '.woff2': 'font/woff2', '.woff': 'font/woff', '.ttf': 'font/ttf' },
  ...{ '.json': 'application/json', '.webmanifest': 'application/manifest+json' },
};
const FRAMES = {
  '/artifact-preview': artifactPreviewHeaders,
  '/artifact-page': artifactPageHeaders,
};

/**
 * Serves the page, answering where, the desktop the browser tests put behind it
 * (tests/app-helper.ts) and how to end it.
 */
export async function serveApp() {
  await build();
  const files = new Map();
  const read = async (path) => {
    if (!files.has(path)) files.set(path, await readFile(join(built, path)).catch(() => undefined));
    return files.get(path);
  };
  const server = createServer(async (request, response) => {
    const pathname = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
    if (FRAMES[pathname]) return response.writeHead(200, FRAMES[pathname]).end(artifactPreviewHtml);
    const path = pathname === '/' || pathname.includes('..') ? '/index.html' : pathname;
    const sample = path.startsWith('/samples/') && join(samples, path.slice('/samples/'.length));
    const file = await (sample ? readFile(sample).catch(() => undefined) : read(path));
    if (!file) return response.writeHead(404).end();
    const kind = KINDS[extname(path)] ?? 'application/octet-stream';
    response.writeHead(200, { 'Content-Type': kind }).end(file);
  });
  await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
  const modules = await createVite({
    configFile: false,
    root: repository,
    cacheDir: join(repository, 'node_modules/.vite-pictures-app'),
    logLevel: 'error',
    appType: 'custom',
    optimizeDeps: { noDiscovery: true },
    resolve: { alias: { $lib: join(repository, 'src/lib') } },
    server: { middlewareMode: true, hmr: false, watch: null },
  });
  const { desktop } = await modules.ssrLoadModule('/tests/app-helper.ts');
  await modules.close();
  const close = () => new Promise((closed) => server.close(closed));
  return { desktop, port: server.address().port, close };
}
