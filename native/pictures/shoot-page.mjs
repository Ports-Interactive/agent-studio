// Pictures the scenes as 1.x draws them: its own components and classes in Edge, whose engine is
// WebView2's, at the size and scale the native controls are pictured at.
import { chromium } from '@playwright/test';
import { svelte, vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { freemem } from 'node:os';
import { basename, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';
import {
  artifactPageHeaders,
  artifactPreviewHeaders,
  artifactPreviewHtml,
} from '../../relay/artifact-preview.ts';
import { serveApp } from './app-page.mjs';
import { samples } from './samples.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const repository = resolve(here, '../..');
/** Pictures of one browser at a time, each in a page of its own: fewer where the computer has little
 * memory free, which others work on too. */
const PAGES = Math.max(2, Math.min(8, Math.floor(freemem() / 2 ** 30)));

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
    const kinds = {
      ...{ '.webm': 'video/webm', '.wav': 'audio/wav', '.png': 'image/png' },
      '.glb': 'application/octet-stream',
    };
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

/** Shoots `shots`, each `{ scene, size, scale, window, steps, theme, look }`, into `folder`. */
export async function shootPage(shots, folder) {
  if (!shots.length) return [];
  await mkdir(folder, { recursive: true });
  const app = shots.some((shot) => shot.app) ? await serveApp() : undefined;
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
  // borders out in whole CSS pixels, which one on such a display does not. So each scale has a
  // browser of its own.
  const browsers = new Map();
  const browserAt = (scale) => {
    if (!browsers.has(scale))
      browsers.set(
        scale,
        chromium.launch({
          channel: 'msedge',
          args: [`--force-device-scale-factor=${scale}`],
          ignoreDefaultArgs: ['--hide-scrollbars'],
        }),
      );
    return browsers.get(scale);
  };
  const waiting = [...shots];
  const tried = new Set();
  const problems = [];
  try {
    // The first page has Vite bundle what the scenes import before the others ask for it.
    const first = waiting.findIndex((shot) => !shot.app);
    if (first >= 0) await shoot(waiting.splice(first, 1)[0]);
    await Promise.all(
      Array.from({ length: PAGES }, async () => {
        for (let shot; (shot = waiting.shift());) await shoot(shot);
      }),
    );
  } finally {
    for (const browser of browsers.values()) await (await browser).close();
    await server.close();
    await app?.close();
  }
  return problems;

  async function shoot(shot) {
    // The native side writes dates and numbers as in the United States, whatever the computer does.
    const context = await (
      await browserAt(shot.scale)
    ).newContext({
      viewport: null,
      colorScheme: shot.theme,
      locale: 'en-US',
    });
    const page = await context.newPage();
    try {
      await fit(context, page, shot.window);
      await page.addInitScript(
        ([theme, look]) => {
          // The frames of the pages it shows keep nothing.
          if (window !== top) return;
          localStorage.setItem('agent-studio.theme', theme);
          if (look) localStorage.setItem('agent-studio.appearance', JSON.stringify(look));
          // The browser underlines words as soon as it has read its dictionaries, in this picture or not.
          addEventListener('DOMContentLoaded', () => {
            document.documentElement.spellcheck = false;
          });
        },
        [shot.theme, shot.look ?? null],
      );
      page.on('pageerror', (error) => problems.push(`${shot.file}: ${error.message}`));
      if (shot.app) await openApp(app, page, shot);
      else {
        // At the time the native side has it, for a component that tells one.
        if (shot.now) await page.clock.setFixedTime(new Date(shot.now));
        await page.goto(`http://127.0.0.1:${port}/?scene=${shot.scene}`);
        await page.waitForSelector('body[data-ready="1"]');
      }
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
      // Text is drawn otherwise on a layer that fades: it goes once nothing moves on it.
      if (after === null) {
        await anew(page);
        await drawn(page);
      }
      const places = await page.evaluate(() => measure());
      await writeFile(join(folder, `${shot.file}.json`), JSON.stringify(places));
      const [width, height] = shot.size;
      await page.screenshot({
        path: join(folder, `${shot.file}.png`),
        clip: { x: 0, y: 0, width, height },
        animations: 'allow',
      });
    } catch (error) {
      // A page the busy computer did not open in time gets another try after the others.
      if (tried.has(shot)) problems.push(`${shot.file}: ${error.message}`);
      else tried.add(shot) && waiting.push(shot);
    } finally {
      await context.close();
    }
  }
}

/** The page's part of a picture's script (page/main.ts), for the app's own page. */
const pictured = (measures) => {
  Object.assign(window, {
    measure() {
      const places = {};
      const add = (key, element) => {
        const { x, y, width, height } = element.getBoundingClientRect();
        const scale = Number.parseFloat(getComputedStyle(element).scale) || 1;
        const [across, down] = [width / scale, height / scale];
        places[key] = [x + (width - across) / 2, y + (height - down) / 2, across, down];
      };
      for (const [key, selector] of Object.entries(measures)) {
        const element = document.querySelector(selector);
        if (element) add(key, element);
      }
      return places;
    },
    still(after) {
      if (after === null) finish();
      for (const animation of document.getAnimations()) {
        // What moves for as long as something lasts stands as it does without motion.
        if (after === null) {
          animation.cancel();
          continue;
        }
        animation.pause();
        animation.currentTime = after;
      }
    },
    finish() {
      const ends = (animation) =>
        Number.isFinite(Number(animation.effect?.getComputedTiming().endTime));
      const moving = document.getAnimations().filter(ends);
      for (const animation of moving) animation.finish();
      return moving.length;
    },
  });
};

/** When a scene that names no time takes place, as the native side has it. */
const NOW = '2026-12-22T15:00:00.000Z';

/** Opens 1.x's own page over the scene's workspace, at its time and place. */
async function openApp(app, page, shot) {
  const {
    conversations = [],
    accounts,
    device,
    installation,
    answers,
    images,
    ...index
  } = shot.workspace;
  await page.clock.setFixedTime(new Date(shot.now ?? NOW));
  await app.desktop(page, (workspace) => {
    for (const key of Object.keys(workspace)) delete workspace[key];
    Object.assign(workspace, index, { conversations });
  });
  // The replies the workspace has running run on: the app says so, and nothing more of them.
  const live = conversations.flatMap(({ id, messages }) =>
    messages
      .filter((message) => message.status === 'running' && message.runId)
      .map(({ runId }) => ({ runId, conversationId: id, job: false, ended: false, seq: 0 })),
  );
  // What the tests' own desktop answers of the computer, its accounts and this device's settings.
  await page.addInitScript(
    ({ accounts, device, installation, live, answers, images, framed }) => {
      if (window !== top) return;
      for (const [name, value] of Object.entries(device ?? {})) localStorage.setItem(name, value);
      const inside = window.__TAURI_INTERNALS__;
      const sample = (name) => new URL(`/samples/${name}.png`, location.href).href;
      inside.convertFileSrc ??= (path, protocol) => {
        // Where a stored image is: a sample by what names its bytes, or the one a scene answers.
        if (protocol === 'studio-image' && images?.[path]) return sample(images[path]);
        // An image a call showed is the sample of the call's name.
        const [kind, , index, call] = path.split('/');
        if (protocol === 'studio-file' && images && kind === 'image')
          return sample(`${call}-${index}`);
        // The frames of the pages it shows stay empty where the native side is no window, in which
        // alone web pages show.
        if (protocol === 'studio-artifact' && framed)
          return new URL(path === 'page' ? '/artifact-page' : '/artifact-preview', location.href)
            .href;
        return answers.read_chat_image
          ? URL.createObjectURL(new Blob([new Uint8Array(answers.read_chat_image)]))
          : 'about:blank';
      };
      // Who listens to what the app tells, for the steps that tell something.
      const callbacks = new Map();
      const heard = [];
      const transform = inside.transformCallback.bind(inside);
      inside.transformCallback = (callback, once) => {
        const id = transform(callback, once);
        callbacks.set(id, callback);
        return id;
      };
      window.tell = (event, payload) => {
        for (const { event: name, handler } of heard)
          if (name === event) callbacks.get(handler)?.({ event, id: handler, payload });
      };
      // Who follows each running reply, for the steps that have one report something.
      const feeds = new Map();
      window.says = (run, events) => {
        const feed = feeds.get(run);
        feed.seq += events.length;
        callbacks.get(feed.channel)({ message: { events, seq: feed.seq }, index: feed.index++ });
      };
      const invoke = inside.invoke.bind(inside);
      inside.invoke = async (command, args) => {
        if (command === 'plugin:event|listen') heard.push(args);
        const answer = answers[command];
        // A window that comes back hears of the sign-ins under way once it has its accounts.
        while (command === 'sign_ins' && !window.loaded) await new Promise(requestAnimationFrame);
        if (answer?.$fails) throw answer.$fails;
        if (answer?.$waits) return new Promise(() => {});
        if (command in answers) return answer;
        if (command === 'live_runs') return live;
        // A window is told all that a running reply did so far as it begins to follow it.
        if (command === 'read_workspace_chats') {
          const chats = JSON.parse(new TextDecoder().decode(await invoke(command, args)));
          for (const read of chats) {
            const whole = window.store.chats.get(read.chat.id).messages;
            const running = new Set(
              whole.filter((one) => one.status === 'running').map((one) => one.id),
            );
            read.kept = read.kept.filter((id) => !running.has(id));
            read.chat.messages = read.chat.messages.map((message) =>
              running.has(message.id) ? whole.find((one) => one.id === message.id) : message,
            );
          }
          return new TextEncoder().encode(JSON.stringify(chats)).buffer;
        }
        if (command === 'follow_run') {
          feeds.set(args.runId, { channel: args.onEvent.id, seq: 0, index: 0 });
          return new Promise(() => {});
        }
        if (command === 'get_installation' && installation) return installation;
        if (command === 'detect_providers' && accounts?.clis) return accounts.clis;
        if (command === 'discover_wsl' && accounts?.wsl) return accounts.wsl;
        if (command === 'inspect_environment_clis' && accounts?.inventories) {
          const found = accounts.inventories[args.environmentId];
          if (found) return found;
          throw 'The stage lists no CLIs there.';
        }
        if (command === 'relay_devices' && accounts?.presence)
          return { peers: accounts.presence, work: [] };
        if (command === 'detect_connection' && accounts?.statuses?.[args.connectionId])
          return accounts.statuses[args.connectionId];
        const own = accounts?.clis?.find((cli) => cli.id === args?.provider);
        if (command === 'detect_connection' && own) return own;
        if (command === 'read_usage' && accounts?.usage?.[args.connectionId])
          return accounts.usage[args.connectionId];
        // A start of the app moves its Active chats to History, which a reload of the page does not.
        if (command === 'app_session')
          return { id: crypto.randomUUID(), startedAt: Date.now(), reloaded: true };
        return invoke(command, args);
      };
    },
    {
      ...{ accounts, device, installation, live, images },
      ...{ answers: answers ?? {}, framed: !!shot.inWindow },
    },
  );
  await page.goto(`http://127.0.0.1:${app.port}/`);
  await page.waitForSelector('.app-shell .conversation-tabs');
  await page.evaluate(() => document.fonts.ready);
  await drawn(page);
  await page.evaluate(() => (window.loaded = true));
  const chat = shot.place && conversations.find((chat) => chat.id === shot.place);
  if (chat) await page.click(`[data-conversation="${chat.id}"]`);
  else if (shot.place?.startsWith('workflow:'))
    await openWorkflow(page, shot.place.slice('workflow:'.length), answers);
  else if (shot.place) await page.click(`.${shot.place}-button`);
  // The pointer is out of the window until a step moves it, and the list at its top, which the click
  // scrolled to a chat further down: as on the native side.
  if (shot.place) await page.mouse.move(-1, -1);
  if (chat) await opened(page);
  if (shot.waits) await page.waitForSelector(shot.waits);
  if (shot.highlight)
    // As the page marks the account it was opened for, with the keyboard on its sign-in.
    await page.evaluate((id) => {
      const row = document.querySelector(`[data-connection="${id}"]`);
      const card = row.closest('.fleet-account');
      card.classList.add('highlighted');
      row.querySelector('.sign-in')?.focus();
    }, shot.highlight);
  if (shot.css) await page.addStyleTag({ content: shot.css });
  await page.evaluate(pictured, shot.measures ?? {});
  await settle(page);
}

/** Waits until a chat that was opened is whole and at its end, where it opens. It draws before it is
 * measured: asked how high it is while it fills, the page takes the end that moves for a reader's
 * scroll, and stays above it. */
async function opened(page) {
  await drawn(page);
  const loaded = () =>
    [...document.querySelectorAll('.chat-scroll img')].every((image) => image.complete);
  await page.waitForFunction(loaded, null, { timeout: 5000 }).catch(() => {});
  await drawn(page);
  await page.evaluate(() => {
    document.querySelector('.conversation-list').scrollTop = 0;
    const chat = document.querySelector('.chat-scroll');
    if (chat) chat.scrollTop = chat.scrollHeight;
  });
  await drawn(page);
}

/** Opens the workflow `id` from the sidebar's Workflow mode, or a new one's chat for `new`. */
async function openWorkflow(page, id, { workflow_store: { docs } }) {
  await page.click('#mode-workflow');
  if (id === 'new') await page.click('.sidebar-modes [aria-label="New workflow"]');
  else {
    const { title } = docs.find((doc) => doc.id === id);
    await page.click(`.workflow-item[title="${title}"]`);
  }
  await page.waitForSelector('.workflow-canvas .workflow-card');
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
  if (what === 'hover' || what === 'press' || what === 'click' || what === 'menu') {
    const button = what === 'menu' ? 'right' : 'left';
    await page.mouse.move(...(await middle(page, on)));
    if (what !== 'hover') {
      await drawn(page);
      await settle(page);
      await page.mouse.down({ button });
    }
    if (what === 'click' || what === 'menu') await page.mouse.up({ button });
  } else if (what === 'release') await page.mouse.up();
  else if (what === 'key') for (let n = more ?? 1; n > 0; n--) await page.keyboard.press(on);
  else if (what === 'type') await page.keyboard.type(on);
  else if (what === 'tell') await page.evaluate(([on, news]) => tell(on, news), [on, more]);
  else if (what === 'says') await page.evaluate(([on, news]) => says(on, news), [on, more]);
  else if (what === 'wheel') {
    // So many notches down.
    await page.mouse.move(...(await middle(page, on)));
    await drawn(page);
    await page.mouse.wheel(0, more * 100);
    await scrolled(page);
  } else if (what === 'away')
    // Where nothing answers the pointer.
    await page.mouse.move(...(await page.evaluate(() => [innerWidth - 2, innerHeight - 2])));
  else throw new Error(`there is no step ${what}`);
  // The page shows what the step did before the next one, or before it is stopped.
  await drawn(page);
  return null;
}

/** Waits until what glides has come to rest. */
function scrolled(page) {
  return page.evaluate(
    () =>
      new Promise((rests) => {
        let last = performance.now() + 100;
        const moves = () => (last = performance.now());
        addEventListener('scroll', moves, true);
        const look = () => {
          if (performance.now() - last < 150) return requestAnimationFrame(look);
          removeEventListener('scroll', moves, true);
          rests();
        };
        look();
      }),
  );
}

/** Waits until the page has drawn what changed. */
function drawn(page) {
  return page.evaluate(
    () => new Promise((shown) => requestAnimationFrame(() => requestAnimationFrame(shown))),
  );
}

/**
 * Has what stays in sight as a page scrolls drawn anew: its layer keeps the part of a pixel it first
 * lay at, wherever what loads above it and the size of the page move it then.
 */
function anew(page) {
  return page.evaluate(async () => {
    const sticks = [...document.querySelectorAll('*')].filter(
      (element) => getComputedStyle(element).position === 'sticky',
    );
    if (!sticks.length) return;
    const before = sticks.map((element) => element.style.position);
    for (const element of sticks) element.style.position = 'static';
    await new Promise((shown) => requestAnimationFrame(() => requestAnimationFrame(shown)));
    sticks.forEach((element, at) => (element.style.position = before[at]));
  });
}

/** Lets everything that moves come to its end, and what that sets off. */
async function settle(page) {
  await page.evaluate(() => document.fonts.ready.then(() => {}));
  for (let quiet = 0, looks = 0; quiet < 2 && looks < 20; looks++) {
    quiet = (await page.evaluate(() => finish())) ? 0 : quiet + 1;
    await drawn(page);
  }
  await page.evaluate(landed);
}

/** A workflow's graph, whose view a clock of its own moves, has come to where it goes. */
async function landed() {
  const graph = document.querySelector('.svelte-flow__viewport');
  if (!graph) return;
  const from = performance.now();
  for (let at = from, before; performance.now() - at < 300 && performance.now() - from < 5000;) {
    await new Promise(requestAnimationFrame);
    if (graph.style.transform !== before) at = performance.now();
    before = graph.style.transform;
  }
}
