// Pictures the scenes as 1.x draws them: its own components and classes in Edge, whose engine is
// WebView2's, at the size and scale the native controls are pictured at.
import { chromium } from '@playwright/test';
import { svelte, vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { basename, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';
import {
  artifactPageHeaders,
  artifactPreviewHeaders,
  artifactPreviewHtml,
} from '../../relay/artifact-preview.ts';
import { samples } from './samples.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const repository = resolve(here, '../..');
/** Pictures of one browser at a time, each in a page of its own. */
const PAGES = 4;

/** Gives the components page/transport.ts in place of the app's transport. */
const standIn = {
  name: 'stand-in-transport',
  enforce: 'pre',
  async resolveId(id, importer) {
    const own = join(here, 'page/transport.ts').replaceAll('\\', '/');
    if (!/\/transport$/.test(id) || importer === own) return;
    const found = await this.resolve(id, importer, { skipSelf: true });
    return found?.id.endsWith('/src/lib/transport.ts') ? own : found;
  },
};

/** Serves the sandboxed frames as the app does, and the samples the pages show. */
const pages = {
  name: 'pages',
  configureServer({ middlewares }) {
    const kinds = { '.webm': 'video/webm', '.glb': 'application/octet-stream' };
    middlewares.use(async (request, response, next) => {
      const { pathname } = new URL(request.url, 'http://localhost');
      const frame = {
        '/artifact-preview': artifactPreviewHeaders,
        '/artifact-page': artifactPageHeaders,
      };
      if (frame[pathname]) return response.writeHead(200, frame[pathname]).end(artifactPreviewHtml);
      if (!pathname.startsWith('/samples/')) return next();
      const name = basename(pathname);
      const kind = kinds[extname(name)] ?? 'text/plain; charset=utf-8';
      response.writeHead(200, { 'Content-Type': kind }).end(await readFile(join(samples, name)));
    });
  },
};

/** Shoots `shots`, each `{ scene, size, window, steps, theme, look }`, into `folder`. */
export async function shootPage(shots, folder, scale) {
  await mkdir(folder, { recursive: true });
  const server = await createServer({
    configFile: false,
    root: join(here, 'page'),
    cacheDir: join(repository, 'node_modules/.vite-pictures'),
    logLevel: 'error',
    plugins: [standIn, pages, svelte({ configFile: false, preprocess: vitePreprocess() })],
    resolve: { alias: { $lib: join(repository, 'src/lib') } },
    server: { port: 0, host: '127.0.0.1', hmr: false, watch: null, fs: { allow: [repository] } },
  });
  await server.listen();
  const { port } = server.httpServer.address();
  // The scale is the display's, as WebView2 has it: a page whose scale is emulated lays text and
  // borders out in whole CSS pixels, which one on such a display does not.
  const browser = await chromium.launch({
    channel: 'msedge',
    args: [`--force-device-scale-factor=${scale}`],
    ignoreDefaultArgs: ['--hide-scrollbars'],
  });
  const waiting = [...shots];
  const problems = [];
  try {
    // The first page has Vite bundle what the scenes import before the others ask for it.
    await shoot(waiting.shift());
    await Promise.all(
      Array.from({ length: PAGES }, async () => {
        for (let shot; (shot = waiting.shift());) await shoot(shot);
      }),
    );
  } finally {
    await browser.close();
    await server.close();
  }
  return problems;

  async function shoot(shot) {
    const context = await browser.newContext({ viewport: null, colorScheme: shot.theme });
    const page = await context.newPage();
    try {
      await fit(context, page, shot.window);
      await page.addInitScript(
        ([theme, look]) => {
          // The frames of the pages it shows keep nothing.
          if (window !== top) return;
          localStorage.setItem('agent-studio.theme', theme);
          if (look) localStorage.setItem('agent-studio.appearance', JSON.stringify(look));
        },
        [shot.theme, shot.look ?? null],
      );
      page.on('pageerror', (error) => problems.push(`${shot.file}: ${error.message}`));
      await page.goto(`http://127.0.0.1:${port}/?scene=${shot.scene}`);
      await page.waitForSelector('body[data-ready="1"]');
      let after = null;
      for (const [at, step] of shot.steps.entries()) {
        // Each step starts once what the one before it set off has settled.
        if (at && step[0] !== 'wait') await settle(page);
        // What is pictured half-way is still under way however long the page takes to be asked.
        if (shot.steps[at + 1]?.[0] === 'wait') await slowly(context, page);
        after = await take(page, step);
      }
      if (after === null) await settle(page);
      await page.evaluate((after) => still(after), after);
      const places = await page.evaluate(() => measure());
      await writeFile(join(folder, `${shot.file}.json`), JSON.stringify(places));
      const [width, height] = shot.size;
      await page.screenshot({
        path: join(folder, `${shot.file}.png`),
        clip: { x: 0, y: 0, width, height },
        animations: 'allow',
      });
    } catch (error) {
      problems.push(`${shot.file}: ${error.message}`);
    } finally {
      await context.close();
    }
  }
}

/** Gives the page its size alone, the scale staying the display's. */
async function fit(context, page, [width, height]) {
  const session = await context.newCDPSession(page);
  const metrics = { width, height, deviceScaleFactor: 0, mobile: false };
  await session.send('Emulation.setDeviceMetricsOverride', metrics);
}

/** Has everything that moves take fifty times as long from now on. */
async function slowly(context, page) {
  const session = await context.newCDPSession(page);
  await session.send('Animation.enable');
  await session.send('Animation.setPlaybackRate', { playbackRate: 0.02 });
}

/** Where the middle of what a step names is. */
async function middle(page, name) {
  const place = await page.evaluate((name) => measure()[name], name);
  if (!place) throw new Error(`the page has no ${name}`);
  const [x, y, width, height] = place;
  return [x + width / 2, y + height / 2];
}

/** Does one step, and answers how long after it the picture is, when it names that. */
async function take(page, [what, on, more]) {
  if (what === 'wait') return on;
  if (what === 'hover' || what === 'press' || what === 'click') {
    await page.mouse.move(...(await middle(page, on)));
    if (what !== 'hover') {
      await drawn(page);
      await settle(page);
      await page.mouse.down();
    }
    if (what === 'click') await page.mouse.up();
  } else if (what === 'release') await page.mouse.up();
  else if (what === 'key') for (let n = more ?? 1; n > 0; n--) await page.keyboard.press(on);
  else if (what === 'type') await page.keyboard.type(on);
  else if (what === 'away')
    // Where nothing answers the pointer.
    await page.mouse.move(...(await page.evaluate(() => [innerWidth - 2, innerHeight - 2])));
  else throw new Error(`there is no step ${what}`);
  // The page shows what the step did before the next one, or before it is stopped.
  await drawn(page);
  return null;
}

/** Waits until the page has drawn what changed. */
function drawn(page) {
  return page.evaluate(
    () => new Promise((shown) => requestAnimationFrame(() => requestAnimationFrame(shown))),
  );
}

/** Lets everything that moves come to its end, and what that sets off. */
async function settle(page) {
  await page.evaluate(() => finish());
  await drawn(page);
  await page.evaluate(() => finish());
  await drawn(page);
}
