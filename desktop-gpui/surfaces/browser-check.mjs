// Exercise the compiled wasm controller with actual cross-origin frames. The
// only test service is a loopback-only origin with a fresh, synthetic host.
import { chromium, devices, expect, webkit } from '@playwright/test';
import assert from 'node:assert/strict';
import { modelPixels } from '../qa/model-pixels.mjs';
import { sample, animated, recordVideo } from '../qa/sample-media.mjs';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32, deflateSync } from 'node:zlib';
import { buildSurfaces, headers, policies } from './assets.mjs';
import { integrity } from '../alerts/build.mjs';
import { artifactRevision } from './artifact-revision.mjs';

const here = dirname(fileURLToPath(import.meta.url));
process.chdir(here);
const run = (cmd, args) => execFileSync(cmd, args, { stdio: 'inherit' });
const target = 'wasm32-unknown-unknown';
const output = resolve('target/browser-check');
const policy = await policies();
const resources = new Set(await buildSurfaces(output));
const tool =
  process.env.GPUI_BINDGEN ||
  resolve('../target/web-tools/bin/wasm-bindgen' + (process.platform === 'win32' ? '.exe' : ''));
if (!existsSync(tool)) throw new Error('Run the GPUI web build first or specify GPUI_BINDGEN.');
const build = JSON.parse(
  execFileSync('cargo', ['metadata', '--locked', '--format-version', '1', '--no-deps']),
).target_directory;
run('cargo', ['build', '--target', target, '--locked', '--example', 'browser']);
run(tool, [
  '--target',
  'web',
  '--no-typescript',
  '--out-dir',
  output,
  join(build, target, 'debug/examples/browser.wasm'),
]);
resources.add('browser.js');
resources.add('browser_bg.wasm');
resources.add('index.html');
writeFileSync(
  join(output, 'index.html'),
  '<meta name="viewport" content="width=device-width,initial-scale=1"><body><script type="module">import init,{Browser} from "./browser.js"; await init();window.driver=new Browser()</script>',
);
const assets = Object.fromEntries(
  [...resources].map((name) => [name, integrity(name, readFileSync(join(output, name)))]),
);
const worker = readFileSync('../web/sw.js', 'utf8')
  .replace('__VERSION__', 'test')
  .replace('__FONT_FILES__', '[]')
  .replace('__RESOURCES__', JSON.stringify(assets));
writeFileSync(join(output, 'sw.js'), worker);

function image(width, height) {
  const word = (n) => {
    const b = Buffer.alloc(4);
    b.writeUInt32BE(n);
    return b;
  };
  const chunk = (type, data) => {
    const raw = Buffer.concat([Buffer.from(type), data]);
    return Buffer.concat([word(data.length), raw, word(crc32(raw))]);
  };
  const raw = Buffer.alloc((width * 3 + 1) * height);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const offset = y * (width * 3 + 1) + 1 + x * 3;
      raw.writeUInt8(Math.round((240 * y) / height), offset);
      raw.writeUInt8(Math.round((220 * x) / width), offset + 1);
      raw.writeUInt8(148, offset + 2);
    }
  const bytes = Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', Buffer.concat([word(width), word(height), Buffer.from([8, 2, 0, 0, 0])])),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
  return {
    data: bytes.toString('base64'),
    bytes: bytes.length,
    width,
    height,
    mediaType: 'image/png',
  };
}
const fixture = {
  pictures: [image(240, 160), image(480, 320)],
  sample: sample(),
  model: animated(),
  document:
    '# Receipt\n\n[Details](https://example.invalid/receipt)\n\n<script>window.unsafe=true</script>\n\n~~~powershell\nWrite-Output "three"\n~~~',
};
const prefix = '/nested/gpui/';
let networkRequests = 0;
const host = createServer((request, response) => {
  const url = new URL(request.url, 'http://localhost');
  const file = url.pathname.slice(prefix.length) || 'index.html';
  networkRequests++;
  if (!url.pathname.startsWith(prefix) || !(resources.has(file) || file === 'sw.js'))
    return response.writeHead(404).end();
  const mime = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.wasm': 'application/wasm',
  }[extname(file)];
  response.writeHead(200, {
    'Content-Type': mime,
    // Match web/serve.mjs. A no-store shell is intentionally ineligible
    // for offline installation, even when its integrity matches.
    'Cache-Control': file === 'sw.js' ? 'no-store' : 'no-cache',
    ...headers(file, policy),
  });
  response.end(readFileSync(join(output, file)));
});
await new Promise((ok, fail) => host.once('error', fail).listen(0, '127.0.0.1', ok));
const origin = 'http://127.0.0.1:' + host.address().port;
const runId = '7be36a76-96ba-4c31-b9c6-3923b434873d';
const screenId = '3f69ad0a-2f31-4a8d-8f91-89067d8b1e27';
const group = (files) => ({ runId, toolId: 'tool-1', files });
const file = (index, name, mediaType) => ({ index, name, mediaType, bytes: 75 });
const pictures = group([file(0, 'After.png', 'image/png'), file(1, 'Before.png', 'image/png')]);

async function test(engine, mobile) {
  const name = engine.name() + (mobile ? '-phone' : '-desktop');
  console.log('Checking ' + name);
  const browser = await engine.launch({
    headless: true,
    args:
      engine === chromium
        ? [
            '--disable-background-networking',
            '--disable-component-update',
            '--enable-unsafe-swiftshader',
          ]
        : [],
  });
  try {
    const context = await browser.newContext({
      ...(mobile ? devices['iPhone 13'] : { viewport: { width: 1100, height: 720 } }),
      // Playwright's serviceWorkers:block injects a navigator.serviceWorker
      // read into *all* frames. Opaque frames rightly reject that read.
      // A fresh origin serves only the static shell worker. route() rejects other origins.
      reducedMotion: 'reduce',
      permissions: [],
    });
    const blocked = [];
    const errors = [];
    await context.route('**/*', (route) => {
      const target = new URL(route.request().url());
      if (target.origin === origin || ['data:', 'blob:'].includes(target.protocol))
        return route.continue();
      blocked.push(target.host);
      return route.abort();
    });
    const page = await context.newPage();
    page.setDefaultTimeout(15000);
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (msg) => {
      if (msg.type() === 'error') console.warn('Frame:', msg.text().slice(0, 190));
    });
    await page.goto(origin + prefix);
    await page.waitForFunction(() => window.driver);
    await page.evaluate((data) => {
      window.events = [];
      window.fixture = data;
      window.saved = { count: 51 };
      window.modelError = false;
      (async () => {
        for (;;) {
          const event = JSON.parse(await driver.next());
          events.push(event);
          if (event.kind === 'action') driver.answer(event.id, true, 'null');
          if (event.kind !== 'request') continue;
          const a = event.args;
          const error = (text) => driver.answer(event.id, false, text);
          const ok = (result) => driver.answer(event.id, true, JSON.stringify(result));
          if (event.environment !== 'desk') {
            error('Wrong environment');
            continue;
          }
          if (event.command === 'manage_screen') {
            const r = a.request;
            if (r.op === 'save') {
              saved[r.key] = r.value;
              ok({});
            } else if (r.op === 'load') ok({ values: saved });
            else if (r.op === 'jobs') ok({ jobs: [] });
            else error('Synthetic failure');
          } else if (event.command === 'read_tool_output_image') ok(data.pictures[a.index]);
          else if (event.command === 'read_tool_output_table') {
            const sheets = [
              { name: 'Small', rows: 4, columns: 3, firstRow: 3, firstColumn: 2 },
              { name: 'Large', rows: 1000000, columns: 500, firstRow: 1, firstColumn: 1 },
            ];
            const meta = sheets[a.sheet];
            const rows = Array.from({ length: Math.min(a.count, meta.rows - a.start) }, (_, r) =>
              Array.from(
                { length: meta.columns },
                (_, c) => String(a.start + r + 1) + ' × ' + String(c + 1),
              ),
            );
            const lengths = Array.from(
              { length: meta.columns },
              (_, c) => (meta.rows + ' × ' + String(c + 1)).length,
            );
            ok({ sheets, sheet: a.sheet, start: a.start, rows, lengths });
          } else if (event.command === 'read_tool_output_document')
            ok({ text: data.document, bytes: data.document.length, complete: true });
          else if (event.command === 'read_tool_output_file')
            ok(a.index === 3 ? window.video : data.sample);
          else if (event.command === 'read_tool_output_model') {
            if (modelError) error('Read failed');
            else ok(data.model);
          } else if (event.command === 'read_tool_output_model_views')
            ok({ views: Array.from({ length: 8 }, (_, i) => data.pictures[i % 2]) });
          else error('Unexpected command');
        }
      })();
    }, fixture);
    const viewport = page.viewportSize();
    const dimensions = mobile ? [0, 0, viewport.width, viewport.height] : [30, 24, 950, 618];
    const show = (id, kind, input, size = dimensions) =>
      page.evaluate(
        ({ id, kind, input, size }) => {
          driver.open(id, kind, typeof input === 'string' ? input : JSON.stringify(input));
          driver.position(id, ...size);
        },
        { id, kind, input, size },
      );
    const ready = (id) =>
      page.waitForFunction((id) => events.some((e) => e.surface === id && e.kind === 'ready'), id);
    const clear = async () => {
      await page.evaluate(() => driver.clear());
      await expect(page.locator('[data-studio-surface]')).toHaveCount(0);
    };
    const current = () => page.frameLocator('[data-studio-surface] > iframe');
    const preview = () => current().frameLocator('iframe');
    const checkCount = async (id, kind, count) => {
      await page.waitForFunction(
        ({ id, kind, count }) =>
          events.filter((e) => e.surface === id && e.kind === kind).length === count,
        { id, kind, count },
      );
    };

    await page.evaluate(() => driver.open('page', 'artifact', '<div>First</div>'));
    await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(resolve)));
    await expect(page.locator('iframe')).toHaveCount(0);
    await show(
      'page',
      'artifact',
      '<button onclick="this.textContent=5">4</button><div style="height:2000px">Preview</div>' +
        '<script>try{top.document.body.textContent="bad"}catch{}; parent.postMessage({type:"studio-screen",id:1,method:"jobs"},"*");' +
        'top.postMessage(JSON.stringify({type:"call",id:1,token:"wrong",call:{method:"jobs"}}),"*");</script>',
    );
    await ready('page');
    await expect(page.locator('iframe')).toHaveAttribute('sandbox', 'allow-scripts');
    await expect(current().locator('iframe')).toHaveAttribute('sandbox', 'allow-scripts');
    await preview().getByRole('button', { name: '4' }).click();
    await expect(preview().getByRole('button')).toHaveText('5');
    await preview()
      .locator('body')
      .evaluate(() => scrollTo(0, 187));
    await checkCount('page', 'scroll', 1);
    await page.evaluate(() => driver.reload('page'));
    await checkCount('page', 'ready', 2);
    await expect
      .poll(() =>
        preview()
          .locator('body')
          .evaluate(() => scrollY),
      )
      .toBe(187);
    assert.equal(
      await page.evaluate(() => events.some((e) => e.kind === 'request' || e.kind === 'action')),
      false,
    );
    await clear();
    await artifactRevision({ page, preview, dimensions, mobile, name, clear, checkCount });
    await show(
      'chart',
      'visual',
      '<section style="height:181px">Height</section>',
      [28, -52, 333, 247],
    );
    await checkCount('chart', 'height', 1);
    await expect(page.locator('[data-studio-surface]')).toHaveCSS('top', '0px');
    await expect(page.locator('[data-studio-surface]')).toHaveCSS('height', '195px');
    await expect(page.locator('iframe')).toHaveCSS('top', '-52px');
    await page.evaluate(() => driver.light('chart'));
    await expect(preview().locator('section')).toHaveText('Height');
    await clear();

    await show('screen', 'screen', {
      id: screenId,
      title: 'Bridge',
      environmentId: 'desk',
      html:
        '<button id="load" onclick="studio.load(\'count\').then(n=>studio.save(\'count\',n+1)).then(()=>studio.chat(String(studio.values.count),{send:true}))">Save</button>' +
        '<button id="fail" onclick="studio.ask(\'test\').catch(e=>this.textContent=e.message)">Ask</button>' +
        '<button id="copy" onclick="studio.copy(String(studio.values.count))">Copy</button>',
    });
    await ready('screen');
    await preview().locator('#load').click();
    await checkCount('screen', 'action', 1);
    const trace = await page.evaluate(() =>
      events.filter((e) => e.surface === 'screen' && ['action', 'request'].includes(e.kind)),
    );
    assert.deepEqual(
      trace.map((e) => e.args?.request?.op || e.action.kind),
      ['load', 'save', 'chat'],
    );
    assert.equal(trace[0].args.request.id, screenId);
    assert.deepEqual(trace[2].action, { kind: 'chat', text: '52', send: true });
    await preview().locator('#fail').click();
    await expect(preview().locator('#fail')).toHaveText('Synthetic failure');
    await page.evaluate(() => driver.retain('elsewhere'));
    await expect(page.locator('iframe')).toBeHidden();
    await page.evaluate((size) => {
      driver.light('screen');
      driver.position('screen', ...size);
    }, dimensions);
    await preview().locator('#copy').click();
    await checkCount('screen', 'action', 2);
    assert.equal(
      await page.evaluate(() => events.filter((e) => e.kind === 'action').at(-1).action.text),
      '52',
    );
    assert.equal(
      await page.evaluate(
        () => events.filter((e) => e.kind === 'ready' && e.surface === 'screen').length,
      ),
      1,
    );
    await clear();
    console.log(name + ' sandbox, clipping, screen bridge and scroll restoration passed');

    const paired={...pictures,compare:true};
    await show('card','inline',paired);
    const surface=()=>current().locator('.surface-image').first();
    await expect(current().locator('img.picture')).toHaveCount(2);
    await expect(current().getByRole('button',{name:'Close',exact:true})).toHaveCount(0);
    await expect(current().getByRole('group',{name:/After.*Before/}).first()).toBeVisible();
    const wheel=async (ctrlKey=false)=>surface().evaluate((node,ctrlKey)=>node.dispatchEvent(
      new WheelEvent('wheel',{bubbles:true,cancelable:true,deltaY:-110,ctrlKey})
    ),ctrlKey);
    assert.equal(await wheel(),false);
    await checkCount('card','readPast',1);
    await expect(current().locator('.surface-image.zoomed')).toHaveCount(0);
    assert.equal(await wheel(true),false);
    await expect(current().locator('.surface-image.zoomed')).toHaveCount(2);
    await current().getByRole('button',{name:'Reset views'}).click();
    await surface().focus();
    assert.equal(await wheel(),false);
    await expect(current().locator('.surface-image.zoomed')).toHaveCount(2);
    await surface().press('Enter');
    await checkCount('card','expand',1);
    await show('card','compare',paired);
    await expect(current().getByRole('dialog')).toBeVisible();
    await expect(current().locator('.surface-image.zoomed')).toHaveCount(2);
    await current().getByRole('radio',{name:'Free'}).click();
    await show('card','inline',paired);
    await expect(current().locator('main.inline')).toBeVisible();
    await expect(current().getByRole('radio',{name:'Free'})).toBeChecked();
    assert.deepEqual(await page.evaluate(()=>events.filter(e=>e.surface==='card' && ['ready','expand','readPast','request'].includes(e.kind)).map(e=>e.kind).sort()),['expand','readPast','ready','request','request']);
    await clear();
    console.log(name+' inline scroll, focus, pinch, Enter, zoom and mode handoff passed');

    await show('compare', 'compare', pictures);
    await expect(current().locator('img.picture')).toHaveCount(2);
    const scale = (index) =>
      current()
        .locator('img.picture')
        .nth(index)
        .evaluate((node) => new DOMMatrix(getComputedStyle(node).transform).a);
    const initial = await scale(0);
    await current().getByRole('button', { name: 'Zoom in' }).click();
    await expect.poll(() => scale(0)).toBeGreaterThan(initial);
    const ratio = async () => (await scale(0)) / (await scale(1));
    assert.ok(Math.abs((await ratio()) - 2) < 0.02);
    await current().getByRole('radio', { name: 'Free' }).click();
    await current().locator('.surface-image').first().press('=');
    assert.ok((await ratio()) > 2.2);
    await current().getByRole('radio', { name: 'Synced' }).click();
    assert.ok(Math.abs((await ratio()) - 2) < 0.02);
    const zoomed = await scale(0);
    await page.evaluate(async ([x, y, width, height]) => {
      for (const factor of [0.75, 0.6, 0.9, 0.5, 1]) {
        driver.position('compare', x, y, width * factor, height * factor);
        await new Promise((resolve) => requestAnimationFrame(resolve));
      }
    }, dimensions);
    await expect.poll(async () => Math.abs((await scale(0)) - zoomed)).toBeLessThan(0.02);
    await expect.poll(async () => Math.abs((await ratio()) - 2)).toBeLessThan(0.02);
    await page.screenshot({ path: join(output, name + '-comparison.png') });
    await clear();

    await show(
      'files',
      'files',
      group([
        file(
          0,
          'Numbers.xlsx',
          'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
        ),
        file(1, 'Report.md', 'text/markdown'),
        file(2, 'Sample.wav', 'audio/wav'),
      ]),
    );
    await expect(current().getByRole('table')).toHaveAttribute('aria-rowcount', '4');
    await current().getByRole('tab', { name: 'Large' }).click();
    await expect(current().getByRole('table')).toHaveAttribute('aria-rowcount', '1000000');
    await current()
      .getByRole('table')
      .evaluate((grid) => {
        grid.scrollTop = grid.scrollHeight;
        grid.scrollLeft = grid.scrollWidth;
      });
    await expect(current().getByText('1000000 × 500', { exact: true })).toBeVisible();
    assert.ok((await current().getByRole('cell').count()) < 2000);
    await page.screenshot({ path: join(output, name + '-table.png') });
    const next = () => current().getByRole('button', { name: 'Next file' }).click();
    await next();
    await expect(current().getByRole('heading', { name: 'Receipt' })).toBeVisible();
    await expect(current().locator('article script')).toHaveCount(0);
    await current()
      .getByRole('link', { name: /Details/ })
      .click();
    await checkCount('files', 'action', 1);
    assert.equal(
      await page.evaluate(() => events.filter((e) => e.kind === 'action').at(-1).action.url),
      'https://example.invalid/receipt',
    );
    await expect(current().locator('article .code-run')).toHaveCount(0);
    await current().getByRole('button', { name: 'Copy', exact: true }).click();
    await checkCount('files', 'action', 2);
    await expect(current().locator('article .code-copy')).toHaveText('Copied');
    assert.deepEqual(
      await page.evaluate(() => events.filter((e) => e.kind === 'action').at(-1).action),
      { kind: 'copy', text: 'Write-Output "three"' },
    );
    await next();
    await expect(current().getByRole('button', { name: 'Play', exact: true })).toBeVisible();
    assert.equal(
      await page.evaluate(() => events.some((e) => e.command === 'read_tool_output_file')),
      false,
    );
    // Playwright's WebKit for Windows decodes WAV over HTTP but rejects
    // both blob: and data: media, even outside an iframe. Probe the same
    // bytes in this document before selecting the supported/error journey.
    const support = await page.evaluate(async () => {
      const player = new Audio();
      player.muted = true;
      const bytes = Uint8Array.from(atob(fixture.sample.data), (c) => c.charCodeAt(0));
      const url = URL.createObjectURL(new Blob([bytes], { type: fixture.sample.mediaType }));
      try {
        return await new Promise((resolve, reject) => {
          const timeout = setTimeout(() => reject(new Error('Audio probe did not answer')), 5000);
          player.onloadedmetadata = () => {
            clearTimeout(timeout);
            resolve(player.duration);
          };
          player.onerror = () => {
            clearTimeout(timeout);
            resolve(-player.error.code);
          };
          player.src = url;
          player.load();
        });
      } finally {
        URL.revokeObjectURL(url);
      }
    });
    if (engine === chromium || process.platform !== 'win32') assert.equal(support, 2);
    await current().getByRole('button', { name: 'Play', exact: true }).click();
    if (support === 2) {
      await expect(current().getByRole('slider')).toBeEnabled();
      await current().getByRole('slider').press('End');
      await current().getByRole('button', { name: 'Mute', exact: true }).click();
      await expect(current().getByRole('button', { name: 'Unmute' })).toBeVisible();
    } else {
      assert.equal(support, -4);
      await expect(current().getByRole('alert')).toContainText('Cannot play this audio.');
      await current().getByRole('button', { name: 'Retry' }).click();
      await expect(current().getByRole('button', { name: 'Play', exact: true })).toBeEnabled();
      console.log(
        'Windows WebKit cannot decode Blob media. Verified visible failure and Retry only.',
      );
    }
    await checkCount('files', 'selected', 2);
    await clear();
    console.log(
      name +
        ' synchronized images, workbook and Markdown passed' +
        (support === 2 ? ', including WAV playback controls' : ''),
    );

    if (engine === chromium) {
      // A short silent video generated in this test's own browser.
      await page.evaluate((video) => { window.video = video; }, await page.evaluate(recordVideo));
      await show('movie', 'files', group([file(3, 'Test.webm', 'video/webm')]));
      await current().getByRole('button', { name: 'Play', exact: true }).click();
      await expect
        .poll(() =>
          current()
            .locator('video')
            .evaluate((v) => v.videoWidth),
        )
        .toBe(300);
      await clear();
      await show('model', 'files', group([file(4, 'Slide.gltf', 'model/gltf+json')]));
      await expect(current().locator('.model-canvas canvas')).toBeVisible({ timeout: 25000 });
      const animation = current().getByRole('combobox', { name: 'Animation' });
      await expect(animation).toBeVisible();
      await animation.click();
      await current().getByRole('option', { name: 'Return' }).click();
      await expect(animation).toHaveText('Return');
      const lighting = current().getByRole('combobox', { name: 'Lighting' });
      await expect(lighting).toHaveText('Studio');
      await lighting.click();
      await page.keyboard.press('End');
      await expect(current().getByRole('option', { name: 'Realistic' })).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(lighting).toHaveAttribute('aria-expanded', 'false');
      await expect(lighting).toBeFocused();
      await expect(lighting).toHaveText('Studio');
      await lighting.click();
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('Enter');
      await expect(lighting).toHaveText('Flat');
      await current().getByRole('button', { name: 'Play animations' }).click();
      await current().getByRole('button', { name: 'Pause animations' }).click();
      await current().getByRole('button', { name: 'Reset views' }).click();
      await page.screenshot({ path: join(output, name + '-model.png') });
      await clear();
      console.log('Silent WebM and full animated glTF with clip, playback and lighting passed');
    }
    // Animated geometry may keep drawing into an invisible GL layer after
    // a resize. Exercise that transition even when motion starts disabled.
    if (engine === chromium || process.platform === 'win32') {
      const group3d = group([file(4, 'Slide.gltf', 'model/gltf+json')]);
      await show('resized', 'files', group3d, [20, 50, 290, 205]);
      const stage = current().locator('.model-canvas canvas');
      await expect(stage).toBeVisible({timeout: 25000});
      const pixel = async () => modelPixels(await page.screenshot({scale:'css'}));
      const enough = (p) => p.bright > p.width * p.height * 0.012;
      await expect(current().getByRole('button', {name: 'Play animations'})).toBeVisible();
      await page.evaluate(a => driver.position('resized', ...a), dimensions);
      await expect.poll(async () => enough(await pixel()), {timeout: 12000}).toBe(true);
      await current().getByRole('button', {name:'Play animations'}).click();
      const before = await pixel();
      await expect.poll(async () => {
        const p = await pixel();
        return enough(p) && Math.abs(p.center - before.center) > 3;
      },{timeout: 12000,intervals:[60,120,180]}).toBe(true);
      await current().getByRole('button', {name:'Pause animations'}).click();
      await page.waitForTimeout(200);
      const held = await pixel();
      await page.waitForTimeout(240);
      const after = await pixel();
      assert(enough(held) && enough(after) && Math.abs(held.center - after.center) < 0.1);
      await page.screenshot({path:join(output,name+'-held-frame.png')});
      await clear();
      console.log(name,'resized model, motion and held pose painted');
    }
    await page.evaluate(() => {
      window.modelError = true;
    });
    await show('fallback', 'files', group([file(4, 'Slide.gltf', 'model/gltf+json')]));
    await expect(current().locator('img.turn')).toBeVisible({ timeout: 20000 });
    if (engine === chromium)
      await expect(current().getByRole('combobox', { name: 'Lighting' })).toHaveText('Flat');
    const before = await current().locator('img.turn').getAttribute('src');
    await current().getByRole('button', { name: 'Turn right' }).click();
    assert.notEqual(await current().locator('img.turn').getAttribute('src'), before);
    await current().getByRole('button', { name: 'Close', exact: true }).click();
    await checkCount('fallback', 'close', 1);
    await clear();

    await show('published', 'published', 'https://claude.ai/code/artifact/' + screenId);
    await checkCount('published', 'external', 1);
    await expect(page.locator('iframe')).toHaveCount(0);
    assert.deepEqual(await page.evaluate(() => events.filter((e) => e.kind === 'failure')), []);
    await clear();
    await page.evaluate(async () => {
      // An unrelated 1.x installation and a sibling GPUI build may share
      // this origin. Neither cache is allowed to supply this app's programs.
      for (const name of [
        'agent-studio-shell-test',
        'studio-gpui-' + location.origin + '/other/-test',
      ]) {
        const other = await caches.open(name);
        await other.put('./surface-preview.html', new Response('Unrelated shell'));
      }
      await navigator.serviceWorker.register('./sw.js');
    });
    // The browser's ready promise never rejects after a failed install.
    // Confirm the worker for this scope activated and claimed this page.
    await page.waitForFunction(async (scope) => {
      const registration = await navigator.serviceWorker.getRegistration(scope);
      const worker = registration?.active ?? registration?.waiting ?? registration?.installing;
      if (!worker || worker.state === 'redundant') throw Error('Surface shell did not install');
      return worker.state === 'activated' && navigator.serviceWorker.controller === worker;
    }, origin + prefix);
    const cache = () =>
      page.evaluate(async () => {
        const scope = (await navigator.serviceWorker.ready).scope;
        const cache = await caches.open('studio-gpui-' + scope + '-test');
        return (await cache.keys()).map((entry) => entry.url.slice(scope.length)).sort();
      });
    assert.deepEqual(await cache(), [...resources].sort());
    const requests = networkRequests;
    await context.setOffline(true);
    await show('offline', 'visual', '<div id="offline">Local fixture</div>');
    await ready('offline');
    await expect(preview().locator('#offline')).toHaveText('Local fixture');
    await clear();
    await show('offline-files', 'files', group([file(1, 'Report.md', 'text/markdown')]));
    await expect(current().getByRole('heading', { name: 'Receipt' })).toBeVisible();
    await clear();
    assert.equal(networkRequests, requests);
    assert.deepEqual(await cache(), [...resources].sort());
    await page.evaluate(async () => {
      for (const name of [
        'agent-studio-shell-test',
        'studio-gpui-' + location.origin + '/other/-test',
      ]) {
        const entry = await caches.match('./surface-preview.html', { cacheName: name });
        if (!entry || (await entry.text()) !== 'Unrelated shell')
          throw Error('Modified another shell cache');
      }
    });
    console.log(name + ' opaque frame and Markdown offline, static cache unchanged');
    assert.deepEqual(await page.evaluate(() => events.filter((e) => e.kind === 'failure')), []);
    assert.deepEqual(blocked, []);
    assert.deepEqual(errors, []);
    console.log(name + ' fallback, teardown and published-page handoff passed, no remote requests');
  } finally {
    await browser.close();
  }
}
try {
  if (!process.argv.includes('--webkit-only')) await test(chromium, false);
  if (!process.argv.includes('--chromium-only')) await test(webkit, true);
} finally {
  host.closeAllConnections();
  await new Promise((resolve) => host.close(resolve));
}
