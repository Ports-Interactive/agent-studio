// The samples made with the kit (../samples/{road,parts,late}.html) beside the same drawn by the design's own
// page: both by Edge at the same size, the samples in the views' page as a window's web view holds them
// (native/web/dist, which `node scripts/native-web.mjs` builds), told a look as the window tells it.
//
//   node native/pictures/mock/samples.mjs <out folder> [road,parts,late] [look,…]
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { openAt, servePage } from './dump.mjs';

const here = (path) => fileURLToPath(new URL(path, import.meta.url));
/** Where the design's page shows what each sample is a port of, what of it, and what is done there. */
const MADE = {
  road: { kind: 'screen', place: 'screens', size: [1294, 1180], of: '.screen-page' },
  parts: { kind: 'screen', place: 'screens', size: [1294, 1540], then: 'go("screen", { screen: "parts" })', of: '.screen-page' },
  // Opened large, with the spaces it has in a chat, which keeps 7 pixels beside it for what scrolls.
  late: {
    kind: 'visual',
    place: 'chat',
    size: [1294, 860],
    then: `dialog('visual', { v: 'late' });
      document.head.append(Object.assign(document.createElement('style'), { textContent: '.as .dialog .visual .v-in { gap: 12px }' }))`,
    of: '.dialog .v-in',
    on: '--surface-overlay',
    beside: 7,
  },
};

/** What the window tells its pages of a look (`look_of` in native/src/web/page.rs). */
const told = ([names, on]) => {
  const [cfg, values] = [own, varsOf(own)];
  const kept = (family) => (/^Geist/.test(family) ? '' : /Saira|Chakra|Quantico/.test(family) ? family : `${family} Variable`);
  const mode = modeOf(cfg);
  return {
    appearance: JSON.stringify({
      version: 1,
      themes: { dark: cfg.dark.theme, light: cfg.light.theme },
      fonts: { interface: kept(fontOf(cfg)), chat: kept(cfg.chatFont || fontOf(cfg)), code: kept(codeFontOf(cfg)) },
      sizes: { interface: cfg.text, chat: cfg.chatText, code: cfg.codeText + 1.5 },
      ligatures: cfg.ligatures,
      corners: CORNERS[cfg.corners],
    }),
    mode,
    surface: values[on],
    own: {
      values: Object.fromEntries(names.filter((name) => values[name] !== undefined).map((name) => [name, String(values[name])])),
      pixels: cfg.game >= 1,
      lines: cfg.lines,
      still: cfg.motion === 'off',
    },
  };
};

/** A policy as the source that gives it to a page says it. */
async function policy(file, name) {
  const source = await readFile(here(`../../../${file}`), 'utf8');
  return new RegExp(`const ${name}: &str = "([^"]*)"`).exec(source)[1];
}

/** Opens the views' page as a web view of the window does, at its addresses and under its policies. */
async function openView(context, width, height) {
  const page = await context.newPage();
  const session = await context.newCDPSession(page);
  await session.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false });
  page.on('pageerror', (error) => console.log('sample', String(error).slice(0, 400)));
  page.on('console', (said) => said.type() === 'error' && console.log('sample', said.text().slice(0, 400)));
  const [own, sandbox] = await Promise.all([policy('native/src/web/files.rs', 'POLICY'), policy('src-tauri/core/src/artifacts.rs', 'FRAME_CSP')]);
  const serve = (address, policy, file) =>
    page.route(`${address}**`, (route) =>
      route.fulfill({ path: here(file(new URL(route.request().url()).pathname)), headers: { 'Content-Security-Policy': policy } }),
    );
  await serve('http://studio-app.localhost/', own, (path) => `../../web/dist${path === '/' ? '/index.html' : path}`);
  await serve('http://studio-artifact.localhost/', sandbox, () => '../../../src/lib/artifact-preview.html');
  await page.addInitScript(() => {
    if (window !== top) return;
    const heard = [];
    window.said = [];
    window.chrome.webview = {
      postMessage: (message) => window.said.push(message),
      addEventListener: (_, hear) => heard.push(hear),
    };
    window.tellPage = (data) => heard.forEach((hear) => hear({ data }));
  });
  await page.goto('http://studio-app.localhost/');
  await page.waitForFunction(() => window.said.some(({ type }) => type === 'ready'));
  return page;
}

async function main() {
  const [out, only, looks] = process.argv.slice(2);
  const named = { studio: null, ...JSON.parse(await readFile(new URL('looks.json', import.meta.url))) };
  await mkdir(out, { recursive: true });
  const design = await servePage(here('page'));
  const styles = await Promise.all(['kit.css', 'pixels.css'].map((file) => readFile(here(`../../../src/lib/kit/${file}`), 'utf8')));
  const names = [...new Set([...styles.join('').matchAll(/var\(--k-([a-z0-9-]+)/g)].map(([, name]) => `--${name}`))];
  const args = ['--force-color-profile=srgb', '--force-device-scale-factor=1.5'];
  const browser = await chromium.launch({ channel: 'msedge', args });
  for (const name of only ? only.split(',') : Object.keys(MADE))
    for (const look of looks ? looks.split(',') : ['studio', 'pixels', 'paper', 'control']) {
      const { kind, place, size, then, of, on = '--bg', beside = 0 } = MADE[name];
      const context = await browser.newContext({ viewport: null, colorScheme: 'dark', reducedMotion: 'reduce', locale: 'en-US' });
      const page = await context.newPage();
      const session = await context.newCDPSession(page);
      await session.send('Emulation.setDeviceMetricsOverride', { width: size[0], height: size[1], deviceScaleFactor: 0, mobile: false });
      await openAt(page, design.address, { place, look: named[look], size });
      if (then) await page.evaluate(then);
      await page.waitForTimeout(500);
      const shows = page.locator(of).first();
      await shows.scrollIntoViewIfNeeded();
      const box = await shows.boundingBox();
      const clip = { x: box.x, y: box.y, width: Math.round(box.width) - beside, height: Math.round(box.height) };
      await writeFile(join(out, `${name}.${look}.design.png`), await page.screenshot({ clip }));
      const shown = await page.evaluate(told, [names, on]);
      const view = await openView(context, clip.width, clip.height);
      const source = await readFile(here(`../samples/${name}.html`), 'utf8');
      const content =
        kind === 'visual'
          ? { kind, source, height: null }
          : { kind, source, screen: { id: name, title: name }, values: {}, shell: 'powershell' };
      await view.evaluate(([content, look]) => tellPage({ type: 'show', turn: 1, page: content, look }), [content, shown]);
      await view.waitForFunction(() => window.said.some(({ type }) => type === 'shown'));
      await view.waitForTimeout(700);
      const heights = await view.evaluate(() => window.said.filter(({ type }) => type === 'height').map(({ height }) => height));
      await writeFile(join(out, `${name}.${look}.sample.png`), await view.screenshot());
      console.log(name, look, `${clip.width}x${clip.height}`, heights.length ? `as high as ${heights.at(-1)}` : '');
      await context.close();
    }
  await browser.close();
  design.close();
}
if (process.argv[1]?.endsWith('samples.mjs')) await main();
