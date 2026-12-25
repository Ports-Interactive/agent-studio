import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative } from 'node:path';
import { afterEach, expect, it } from 'vitest';
import { createServer, type ServerOptions, type ViteDevServer } from 'vite';
import config from '../../vite.config.js';

let server: ViteDevServer | undefined;
let root: string | undefined;
afterEach(async () => {
  await server?.close();
  if (root) rmSync(root, { recursive: true, force: true });
  server = root = undefined;
});

it('watches the sources, and none of the folders that builds and tests write', async () => {
  const { server: options } = (config as () => { server: ServerOptions })();
  // By its long name: Node's watcher ends the process on Windows' short ones.
  root = realpathSync.native(mkdtempSync(join(tmpdir(), 'agent-studio-page-server-')));
  const written = ['build', 'artifacts', 'test-results', '.relay-data', 'src-tauri'];
  for (const folder of ['src/lib', ...written.map((name) => `${name}/inside`)]) {
    mkdirSync(join(root, folder), { recursive: true });
    writeFileSync(join(root, folder, 'file.txt'), 'text');
  }
  server = await createServer({
    root,
    configFile: false,
    logLevel: 'silent',
    server: { middlewareMode: true, ws: false, watch: options.watch },
  });
  const watched = () =>
    Object.keys(server!.watcher.getWatched()).map((path) =>
      relative(root!, path).replaceAll('\\', '/'),
    );
  await expect.poll(watched).toContain('src/lib');
  // Node on Windows reads a watched folder that was deleted without end, as `npm run build`
  // deletes `build` beside a page server.
  const kept = watched().filter((path) => written.some((name) => path.startsWith(name)));
  expect(kept).toEqual([]);
});
