// Windows release pair. Supply the fixture printed by build-reference.mjs.
// The ordinary journey records screenshots and checks functionality only.
import assert from 'node:assert/strict';
import { join, basename } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import fs from 'node:fs';
import { workload } from './workload.mjs';
import { fresh } from './isolation.mjs';
import { binaries, createNative, launchNative, until } from './desktop.mjs';
import { visible } from './paint.mjs';
import { measure, meter } from './sample.mjs';

const args = process.argv.slice(2);
const out = fresh('native-pair-');
console.log('Screens', out);
const prepared = args.find((a) => a.startsWith('--prepared='))?.slice('--prepared='.length);
if (measure) assert(prepared, 'Stage both binaries with --prepare first.');
const programs = binaries(out, args[0], prepared);
if (args.includes('--prepare')) {
  assert(!prepared);
  console.log('Staged', basename(out));
  process.exit(0);
}
const sample = workload({ long: args.includes('--long') });
const list = args.includes('--gpui')
  ? ['gpui']
  : args.includes('--tauri')
    ? ['tauri']
    : ['tauri', 'gpui'];
if (args.includes('--reverse')) list.reverse();
const labs = list.map((kind) => createNative(kind, programs, sample));
// Diagnostic captures for color-managed Windows displays only. Keep the
// measurement series and both production binaries on the system default.
if (args.includes('--srgb')) {
  assert(!measure && list.length === 1 && list[0] === 'tauri');
  labs[0].env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--force-color-profile=srgb';
}
console.log('Corpus', basename(sample.folder), sample.size, sample.target.messages.length);
const records = [];
const controller = await meter();

async function journey(driver, warm) {
  const { kind, desktop, window, work, click, shot, data, scale, start, shown, pid } = driver;
  const stem = kind + (warm ? '-warm' : '');
  const record = { kind, warm, scale, bytes: work.size, messages: work.target.messages.length };
  if (measure) record.shownMs = shown - start;
  const screen = async (label, test, begin = 0) => {
    const path = join(out, stem + '-' + label + '.png');
    let last;
    try {
      const elapsed = await until(async () => {
        await shot(path);
        const sampled = performance.now();
        last = visible(path, scale);
        return last[test] && { ms: sampled - begin };
      }, 'Wait for visible ' + label);
      if (measure && begin) record[label + 'Ms'] = elapsed.ms;
    } catch (error) {
      console.error('Paint', label, last);
      throw error;
    }
    // Save settled pixels separately from the first successful presentation.
    await pause(500);
    await shot(path);
    assert(visible(path, scale)[test], 'Unstable screen ' + label);
  };
  console.log(stem, 'opened', scale, window.width, window.height);
  await screen('welcome', 'welcome', start);
  await click(137, 161);
  await screen('history', 'history');
  const select = async (first, label) => {
    await click(91, first ? 233 : 264);
    await screen(label, first ? 'first' : 'second', performance.now());
  };
  await select(true, 'chat');
  if (measure && warm) {
    await pause(1800);
    record.idle = await controller.observe(pid);
    if (kind === 'tauri') assert(record.idle.live > 1, 'Include the WebView2 renderers');
    await pause(3500);
    record.settled = await controller.observe(pid);
    if (kind === 'tauri') assert(record.settled.live > 1, 'Keep the WebView2 renderers');
  }
  await click(470, 591);
  await pause(180);
  const word = warm ? ' again' : 'sample';
  if (controller && !warm) record.typed = await controller.input('type', driver);
  else assert(await desktop.type(window.window, word, 25));
  await screen('typing', 'first');
  const draftPath = join(data, 'drafts.json');
  const draft = () =>
    fs.existsSync(draftPath) &&
    JSON.parse(fs.readFileSync(draftPath, 'utf8')).drafts.find(
      (d) => d.key === 'chat:' + work.target.id,
    )?.text;
  await until(() => draft() === (warm ? 'sample again' : 'sample'), 'Durable typed text');
  await select(false, 'second');
  await select(true, 'restored');
  assert.equal(draft(), warm ? 'sample again' : 'sample');
  if (warm) {
    const mode = async (minimized) =>
      (await desktop.windows(pid)).some(
        (w) => w.window === window.window && w.visible && w.minimized === minimized,
      );
    assert(await desktop.show(window.window, 7));
    await until(() => mode(true), 'Wait for minimized window');
    if (measure) {
      await pause(800);
      record.minimized = await controller.observe(pid);
      assert(await mode(true));
    }
    assert(await desktop.show(window.window, 9));
    await until(() => mode(false), 'Wait for restored window');
    await desktop.activate(window.window);
    await screen('reopened', 'first');
    if (controller) {
      record.wheel = await controller.input('wheel', driver);
      await shot(join(out, stem + '-wheel.png'));
    }
  }
  console.log(stem, 'switched and restored');
  return record;
}

try {
  for (const lab of labs) {
    console.log('Profile', lab.kind, basename(lab.dir));
    for (const warm of [false, true]) {
      const completed = await launchNative(lab, (driver) => journey(driver, warm));
      const saved = JSON.parse(fs.readFileSync(join(lab.data, 'workspace.json'), 'utf8'));
      assert.equal(saved.version, 4, 'Upgrade on first opening');
      records.push(completed);
      if (measure)
        fs.writeFileSync(
          join(out, 'windows.json'),
          JSON.stringify({ prepared, reference: args[0], records }, null, 2),
        );
    }
  }
} finally {
  await controller?.close();
}
console.log('Passed', out);
