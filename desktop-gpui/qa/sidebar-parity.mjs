// Match the two actual phone sidebars, including live updates and unread dots.
// Both use fresh loopback relays, synthetic chats and isolated browser profiles.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { publicFiles, servePublic } from '../../relay/web.ts';
import { installation, largeWorkspace } from '../../tests/large-workspace.ts';
import { fixture, pwaFixture, testDevice } from '../relay-client/tests/fixture.mjs';
import { launch, phone } from './phone.mjs';

const require = createRequire(import.meta.url);
const { PNG } = require(
  join(dirname(require.resolve('playwright-core/package.json')), 'lib', 'utilsBundle.js'),
);
const root = fileURLToPath(new URL('../../', import.meta.url));
const reference = publicFiles(join(root, 'build'));
assert(reference.has('/service-worker.js'), 'Build the Svelte app before the comparison');
const folder = join(root, 'artifacts', 'gpui');
mkdirSync(folder, { recursive: true });
const out = mkdtempSync(join(folder, 'sidebar-pair-'));
console.log(out);

const { fleet, conversations } = largeWorkspace();
const saved = conversations.slice(6, 10);
const names = ['Map the coast', 'Harbor pass', 'Light signals', 'Night watch'];
const pins = saved.map((c, i) => {
  c.title = names[i];
  return { conversationId: c.id, at: new Date(Date.now() - (i + 1) * 60_000).toISOString() };
});
for (const c of conversations.slice(-3)) c.archived = true;
const ids = saved.map((c) => c.id);
const task = ['Harbor', 'Island', 'Pier'];
const current = (c) => c.messages.at(-1);
function running() {
  const live = structuredClone(saved);
  const stamp = Date.now();
  const started = new Date(stamp - 22_000).toISOString();
  for (const [i, c] of live.entries()) {
    c.updatedAt = new Date(stamp - i * 1000).toISOString();
    const create = (role, text) => ({
      id: randomUUID(),
      role,
      status: 'complete',
      createdAt: c.updatedAt,
      blocks: [{ type: 'markdown', text }],
    });
    c.messages.push(create('user', 'Check the marina.'), {
      ...create('assistant', 'Checking the chart.'),
      status: 'running',
      createdAt: started,
      settings: c.settings,
      runId: randomUUID(),
    });
  }
  const chart = current(live[0]);
  chart.compactions = [{ id: randomUUID(), revision: 1, trigger: 'auto', status: 'running' }];
  chart.plan = {
    revision: 1,
    steps: task.map((title, i) => ({
      title,
      id: String(i + 1),
      status: ['complete', 'running', 'pending'][i],
    })),
  };
  current(live[1]).questions = [
    {
      id: randomUUID(),
      status: 'pending',
      revision: 1,
      questions: [
        {
          id: 'harbor',
          header: 'Harbor',
          question: 'Which harbor?',
          options: [
            { label: 'North', description: '' },
            { label: 'South', description: '' },
          ],
          multiSelect: false,
        },
      ],
    },
  ];
  current(live[3]).resting = { revision: 1, until: stamp + 3_600_000 };
  return live;
}

async function publish(device, upsert) {
  const { revision } = await device.call('v1/state/revision');
  const report = await device.call('v1/state/patch', { revision, upsert });
  assert(!report.conflict);
}

const rect = async (loc) => {
  const b = await loc.boundingBox();
  assert(b && b.width > 0 && b.height > 0);
  return b;
};
const near = (a, b, what, tolerance = 1) =>
  assert(Math.abs(a - b) <= tolerance, what + ' was ' + a + ', expected ' + b);

function unread(image, row) {
  // Deliberately sample the trailing half: model/account tiles are also
  // allowed to be green. The solid eight-pixel dot has a dimmer halo.
  const { data, width } = PNG.sync.read(image);
  const xs = [],
    ys = [];
  for (let x = Math.round(row.x + row.width / 2); x < row.x + row.width; x++) {
    for (let y = Math.round(row.y); y < row.y + row.height; y++) {
      const i = (y * width + x) * 4;
      // The elapsed time to the left uses lime. Success has more blue than red.
      const r = data[i],
        g = data[i + 1],
        b = data[i + 2];
      if (g < 145 || g - r < 32 || g - b < 15 || b - r < 14) continue;
      xs.push(x);
      ys.push(y);
    }
  }
  if (!xs.length) return null;
  const l = Math.min(...xs),
    r = Math.max(...xs);
  const top = Math.min(...ys),
    bottom = Math.max(...ys);
  return {
    x: (l + r + 1) / 2,
    y: (top + bottom + 1) / 2,
    w: r - l + 1,
    h: bottom - top + 1,
  };
}

async function motion(page, getMark, reduced) {
  await page.emulateMedia({ reducedMotion: reduced ? 'reduce' : 'no-preference' });
  await pause(400);
  const sample = async () => {
    const clip = await getMark(reduced);
    const raw = PNG.sync.read(await page.screenshot({ clip, scale: 'device' }));
    assert(new Set(raw.data).size > 8, 'Compaction mark is visible');
    const same = JSON.stringify(clip) === JSON.stringify(await getMark(reduced));
    return { clip, pixels: raw.data, same };
  };
  // A clock rolling from 9s to 10s can push a mark to the left. Compare
  // pixels only at identical bounds in stable layouts.
  let stable = 0,
    moved = false;
  for (const delay of [140, 260, 380, 530, 270]) {
    const a = await sample();
    await pause(delay);
    const b = await sample();
    if (a.same && b.same && JSON.stringify(a.clip) === JSON.stringify(b.clip)) {
      stable++;
      moved ||= !a.pixels.equals(b.pixels);
      if (moved || (reduced && stable >= 2)) return { ...a.clip, moved };
    }
  }
  assert(stable);
  return { ...(await getMark(reduced)), moved };
}

async function take(browser, gpui, width) {
  const options = { answer: 32_000_000 };
  const relay = gpui
    ? await pwaFixture(options)
    : await fixture({ ...options, serve: (req, res) => servePublic(req, res, reference) });
  const device = testDevice(relay, installation.id);
  const tag = [browser.browserType().name(), width, gpui ? 'gpui' : 'svelte'].join('-');
  const context = await browser.newContext({
    ...phone,
    viewport: { width, height: 844 },
    reducedMotion: 'no-preference',
    colorScheme: 'dark',
  });
  const page = await context.newPage();
  page.setDefaultTimeout(30000);
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.replaceAll(relay.key, '[fixture]')));
  const button = (name) => page.getByRole('button', { name, exact: typeof name === 'string' });
  const tap = async (element) => {
    await element.waitFor();
    const { x, y, width, height } = await rect(element);
    await page.touchscreen.tap(x + width / 2, y + height / 2);
  };
  const shot = async (label) => {
    await page.evaluate(() => document.fonts.ready);
    await pause(520);
    return page.screenshot({ path: join(out, tag + '-' + label + '.png'), scale: 'css' });
  };
  const row = (i) =>
    gpui
      ? button(new RegExp('^' + names[i] + '(,|$)'))
      : page.locator('[data-conversation="' + ids[i] + '"]');
  const open = async () => {
    await tap(button('Open conversations'));
    await row(0).waitFor();
    if (gpui)
      await page.waitForFunction(() => window.studioFrame?.navigation?.drawer?.progress === 1);
    else
      await page.waitForFunction(
        () => document.querySelector('.sidebar')?.getBoundingClientRect().x === 0,
      );
  };
  const status = async (i, text) => {
    const expression = new RegExp('^' + names[i] + ', .*' + text, 'i');
    await button(expression).waitFor();
  };
  const pending = async (count) => {
    const status = page.getByRole('status', { name: count + ' pending chats', exact: true });
    await status.waitFor();
    assert.equal(await status.getAttribute('aria-live'), 'polite');
    assert.equal(await status.textContent(), String(count));
    if (!gpui) return rect(page.locator('.pending-chat-count'));
    assert.equal(await status.getAttribute('aria-atomic'), 'true');
    const b = await page.evaluate(() => window.studioFrame.controls['pending-count']);
    assert(b, 'Visible pending chat badge');
    const [x, y, width, height] = b;
    return { x, y, width, height };
  };
  const result = {};
  let signedIn = false;
  try {
    await device.call(
      'v1/state',
      { revision: 0, workspace: { fleet, conversations, pins } },
      'PUT',
    );
    await page.goto(relay.origin + (gpui ? '/?qa=1' : '/'));
    const field = (name) =>
      gpui
        ? page.getByRole('textbox', { name, exact: true })
        : page.getByLabel(name, { exact: true });
    if (gpui) {
      await field('Workspace key').focus();
      await page.waitForFunction(() => document.activeElement.tagName === 'TEXTAREA');
      await page.keyboard.insertText(relay.key);
      await page.waitForFunction(
        () => !document.querySelector('[aria-label="Sign in"][aria-disabled=true]'),
      );
      await tap(button('Sign in'));
    } else {
      // A semantic DOM click also waits for Svelte's disabled submit button
      // and layout to settle. The sidebar below still uses real touch input.
      await field('Workspace key').fill(relay.key);
      await button('Sign in').click();
    }
    await field('Message').waitFor();
    signedIn = true;
    await shot('welcome');
    await open();
    await row(3).waitFor();
    await shot('idle');
    await page.getByRole('tab', { name: 'Agent', exact: true }).waitFor();
    result.badge = await pending(21);
    const pinned = gpui ? button('Pinned') : page.getByRole('heading', { name: 'Pinned' });
    result.heading = await rect(pinned);
    if (gpui) assert.equal(await pinned.getAttribute('aria-expanded'), 'true');
    result.rows = await Promise.all(names.map((_, i) => rect(row(i))));
    result.archive = await rect(button('Move ' + names[2] + ' to history'));
    result.menu = await row(2).getAttribute('aria-haspopup');
    result.shortcuts = await row(2).getAttribute('aria-keyshortcuts');
    result.uses = await row(2).evaluate((el) => {
      const desc = el.getAttribute('aria-describedby');
      return (
        (desc && document.getElementById(desc)?.getAttribute('aria-label')) ||
        el.getAttribute('aria-description')
      );
    });
    console.log(tag, 'rows', JSON.stringify(result));
    // Record these transitions using the ordinary paired state protocol.
    // No tool or provider executable runs in this test.
    const live = running();
    await publish(device, live);
    await status(0, 'compacting context');
    await status(0, 'plan step 2 of 3');
    await status(3, 'resting');
    const mark = async (reduced) => {
      if (!gpui) return rect(row(0).locator('.conversation-compacting'));
      const key = 'nav-mark/' + ids[0] + '/Compact/' + (reduced ? '0' : '1');
      await page.waitForFunction((k) => window.studioFrame.controls[k], key);
      const [x, y, width, height] = await page.evaluate((k) => window.studioFrame.controls[k], key);
      return { x, y, width, height };
    };
    const question = async () => {
      if (!gpui) return rect(row(1).locator('.conversation-waiting'));
      const key = 'nav-mark/' + ids[1] + '/Question/0';
      await page.waitForFunction((k) => window.studioFrame.controls[k], key);
      const [x, y, width, height] = await page.evaluate((k) => window.studioFrame.controls[k], key);
      return { x, y, width, height };
    };
    await shot('active');
    result.runningBadge = await pending(18);
    result.animated = await motion(page, mark, false);
    result.reduced = await motion(page, mark, true);
    result.question = await question();
    assert(result.animated.moved && !result.reduced.moved);
    await shot('reduced');
    const stamp = new Date().toISOString();
    current(live[0]).interim = [{ id: randomUUID(), at: stamp }];
    current(live[2]).status = 'complete';
    current(live[2]).blocks = [{ type: 'markdown', text: 'The beacon is visible.' }];
    live[0].updatedAt = live[2].updatedAt = stamp;
    await publish(device, [live[0], live[2]]);
    await status(0, 'new message');
    await status(2, 'new reply');
    const image = await shot('unread');
    result.finishedBadge = await pending(19);
    result.message = unread(image, await rect(row(0)));
    result.finished = unread(image, await rect(row(2)));
    console.log(tag, 'activity', JSON.stringify(result));
    assert(result.finished && result.message, 'Both reply and interim message show unread marks');
    for (const dot of [result.finished, result.message]) {
      near(dot.w, 8, 'Unread diameter');
      near(dot.h, 8, 'Unread height');
    }
    await tap(row(2));
    if (gpui)
      await page.waitForFunction(
        () =>
          !window.studioFrame.drawer &&
          !window.studioFrame.loadingChat &&
          window.studioFrame.messages === 4,
      );
    else await page.getByText('The beacon is visible.', { exact: true }).waitFor();
    await shot('chat');
    await open();
    await button(names[2]).waitFor();
    await status(0, 'new message');
    await pending(19);
    const seen = await shot('read');
    assert(!unread(seen, await rect(row(2))), 'Opening a chat clears its unread mark');
    assert(unread(seen, await rect(row(0))), 'Another chat keeps its unread mark');
    assert.equal(await row(2).getAttribute('aria-current'), 'page');
    const history = page.getByRole('tab', { name: /^History/ });
    await tap(history);
    await button('Saved chat 24').waitFor();
    await shot('history');
    await tap(page.getByRole('tab', { name: /^Active/ }));
    await row(0).waitFor();
    await status(0, 'new message');
    assert.deepEqual(errors, []);
    writeFileSync(join(out, tag + '.json'), JSON.stringify(result, null, 2));
    return result;
  } catch (e) {
    if (signedIn) await shot('failure').catch(() => {});
    throw e;
  } finally {
    await context.close();
    await relay.close();
  }
}

function compare(a, b) {
  const same = (target, actual, label, shift = 0) => {
    for (const name of ['x', 'y', 'width', 'height'])
      near(actual[name], target[name] + (name === 'y' ? shift : 0), label + ' ' + name);
  };
  for (const key of ['badge', 'runningBadge', 'finishedBadge']) same(a[key], b[key], key);
  // Pinned is a static label in 1.x. The GPUI disclosure has a full 44px
  // touch target. Require only that specific change to the rows below it.
  near(a.heading.height, 28, 'Reference heading', 0);
  near(b.heading.height, 44, 'Disclosure target', 0);
  same({ ...a.heading, height: 44 }, b.heading, 'Pinned');
  const shift = 44 - 28;
  a.rows.forEach((expected, i) => same(expected, b.rows[i], 'Row ' + i, shift));
  same(a.archive, b.archive, 'Move to history', shift);
  for (const key of ['message', 'finished']) {
    for (const n of ['x', 'y', 'w', 'h'])
      near(b[key][n], a[key][n] + (n === 'y' ? shift : 0), key + ' marker ' + n, 1.5);
  }
  same(a.question, b.question, 'Question', shift);
  for (const key of ['animated', 'reduced']) {
    // Font rasterizers can disagree on the clock's exact width. The mark
    // itself must keep its size and remain centered in the same row.
    for (const n of ['width', 'height', 'y'])
      near(b[key][n], a[key][n] + (n === 'y' ? shift : 0), key + ' ' + n);
    near(b[key].x, a[key].x, key + ' before timer', 2);
  }
  assert.equal(a.menu, 'menu');
  assert.equal(b.menu, a.menu);
  for (const key of a.shortcuts.split(' ')) assert(b.shortcuts.split(' ').includes(key));
  assert(a.uses?.includes('Opus') && a.uses?.includes('Account 1'));
  assert.equal(b.uses, a.uses);
  console.log('Matched row hit areas, status, motion, navigation and accessible metadata');
}

const comparisons = [];
for (const engine of [chromium, webkit]) {
  if (process.env.STUDIO_TEST_WEB && process.env.STUDIO_TEST_WEB !== engine.name()) continue;
  const browser = await launch(engine);
  try {
    for (const width of [390, 320]) {
      const value = await take(browser, false, width);
      comparisons.push([value, await take(browser, true, width)]);
    }
  } finally {
    await browser.close();
  }
}
assert(comparisons.length > 0, 'Selected at least one browser');
for (const [reference, current] of comparisons) compare(reference, current);
