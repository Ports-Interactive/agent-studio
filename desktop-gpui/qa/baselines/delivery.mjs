// Two independent Claude stream-json conversations through the ordinary
// composer. Hold the fixture at known checkpoints until each real window
// has painted its partial response. Never start an installed provider.
import assert from 'node:assert/strict';
import { join, basename } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import fs from 'node:fs';
import { workload } from './workload.mjs';
import { fresh } from './isolation.mjs';
import { binaries, createNative, launchNative, until } from './desktop.mjs';
import { deliveryWidth, visible } from './paint.mjs';
import { measure, meter } from './sample.mjs';

const args = process.argv.slice(2);
const out = fresh('stream-pair-');
console.log('Screens', out);
const prepared = args.find((a) => a.startsWith('--prepared='))?.slice('--prepared='.length);
if (measure) assert(prepared, 'Stage both releases before measuring');
const programs = binaries(out, args[0], prepared);
const work = workload({ long: args.includes('--long') });
const clients = args.includes('--gpui')
  ? ['gpui']
  : args.includes('--tauri')
    ? ['tauri']
    : ['tauri', 'gpui'];
if (args.includes('--reverse')) clients.reverse();
const rows = [];
const controller = await meter();
const chats = { one: work.target, two: work.second };

function read(data, source) {
  const index = JSON.parse(fs.readFileSync(join(data, 'workspace.json'), 'utf8'));
  if (index.version !== 4) return;
  const desc = index.chats.find((c) => c.id === source.id);
  assert(desc && basename(desc.file) === desc.file);
  try {
    return JSON.parse(fs.readFileSync(join(data, 'chats', desc.file), 'utf8'));
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
    // An atomic replacement may already have retired this revision.
  }
}

function saved(data, tag, stage) {
  const source = chats[tag];
  const chat = read(data, source);
  if (!chat || chat.messages.length !== source.messages.length + 2) return false;
  const [question, reply] = chat.messages.slice(-2);
  assert.equal(question.role, 'user');
  assert.equal(question.blocks[0].text, 'paired delivery ' + tag);
  assert.equal(reply.role, 'assistant');
  if (reply.status === 'error') throw Error('The synthetic reply failed in ' + tag);
  if (reply.status !== (stage === 'complete' ? 'complete' : 'running')) return false;
  // The Claude adapter records an unfinished stream as revisioned progress.
  // Its completed response becomes markdown when the result arrives.
  const pending = stage !== 'complete';
  const notice = reply.blocks.filter((b) => b.progress?.id === 'studio-session-bootstrap');
  if (!notice.length) return false;
  assert.equal(notice.length, 1);
  assert(notice[0].text.startsWith('Continuing this older chat from its saved messages.'));
  const parts = reply.blocks.filter((b) =>
    pending
      ? b !== notice[0] && b.type === 'activity' && b.progress?.revision > 0
      : b.type === 'markdown',
  );
  const answer = parts.map((b) => b.text).join('');
  if (!answer.includes('Reading project ' + tag + '.')) return false;
  if (stage === 'first') return answer === 'Reading project ' + tag + '.\n\n' + '█'.repeat(15);
  if (!answer.includes('Verified ' + tag + '.')) return false;
  assert.equal(parts.length, 1, 'One coherent response');
  assert(answer.endsWith('█'.repeat(tag === 'one' ? 36 : 27)));
  const expected = Array.from({ length: 72 }, (_, i) => i + 1);
  assert.deepEqual(
    [...answer.matchAll(/let value = (\d+);/g)].map((m) => Number(m[1])),
    expected,
  );
  assert(!answer.includes(tag === 'one' ? 'project two' : 'project one'));
  return true;
}

async function journey(driver, bus, replay = false) {
  const { kind, desktop, window, click, shot, data, scale, pid } = driver;
  const result = {
    kind,
    messages: work.target.messages.length,
    reference: args[0],
    prepared,
    scale,
  };
  const signal = (name) => fs.writeFileSync(join(bus, name), '1', { flag: 'wx' });
  const seen = (name) => fs.existsSync(join(bus, name));
  const path = (name) => join(out, kind + (replay ? '-restore-' : '-') + name + '.png');
  async function screen(name, test) {
    const file = path(name);
    await until(
      async () => {
        await shot(file);
        return visible(file, scale)[test];
      },
      kind + ' ' + name,
    );
    await pause(470);
    await shot(file);
    assert(visible(file, scale)[test]);
    return file;
  }
  const pinned = () =>
    JSON.parse(fs.readFileSync(join(data, 'workspace.json'), 'utf8'))
      .rest.pins.slice()
      .sort((a, b) => b.at.localeCompare(a.at))
      .map((p) => p.conversationId);
  async function checkpoint(tag) {
    // Plain text deltas do not force a disk write in 1.x (savesAtOnce).
    // Both applications must include pending text in the next explicit
    // save. Exercise the actual pin control after each paint measurement.
    const x = kind === 'gpui' ? 963 : 989;
    assert(pinned().includes(chats[tag].id));
    await click(x, 69);
    await until(() => !pinned().includes(chats[tag].id), 'Unpin ' + tag);
    await click(x, 69);
    await until(() => pinned()[0] === chats[tag].id, 'Pin ' + tag);
    await pause(260);
  }
  let foregroundWidth;
  const firstWidth = {};
  async function select(tag, history = false, returning = false) {
    if (history) {
      await click(137, 161);
      await pause(420);
    }
    // After sending the first message it is in Active. The second chat
    // then occupies History's first pinned row until it is sent too.
    const index = history ? 0 : pinned().indexOf(chats[tag].id);
    assert(index === 0 || index === 1);
    const start = returning && measure ? performance.now() : 0;
    await click(91, 233 + index * 31);
    // Both replies have a marker. Count only the frame on which the
    // header and the visible content both belong to the returning chat.
    if (returning) await painted(tag, true, start, true);
    await screen(tag + '-open', tag === 'one' ? 'first' : 'second');
  }
  async function painted(tag, tail, start, returning = false) {
    const label = tag + (tail ? '-tail' : '-first');
    const file = path(label);
    const width = await until(
      async () => {
        await shot(file);
        const arrival = measure ? performance.now() - start : undefined;
        const ink = deliveryWidth(file, scale);
        if (ink < (tail ? 200 : 100)) return;
        if (tail && !replay && ink < firstWidth[tag] * 1.5) return;
        if (returning && ink < foregroundWidth * 1.2) return;
        if (returning && !visible(file, scale)[tag === 'one' ? 'first' : 'second']) return;
        if (measure && !replay) result[returning ? 'returnMs' : label + 'Ms'] = arrival;
        return ink;
      },
      kind + ' paint ' + label,
      15500,
    );
    console.log(kind, label, 'painted', width);
    return width;
  }
  const savedBoth = (stage) => ['one', 'two'].every((tag) => saved(data, tag, stage));
  await screen('welcome', 'welcome');
  await click(137, 161);
  await screen('history', 'history');
  if (replay) {
    const widths = [];
    for (const tag of ['one', 'two']) {
      await select(tag);
      widths.push(await painted(tag, true, 0));
      assert(saved(data, tag, 'complete'));
    }
    assert(widths[0] > widths[1] * 1.2, 'Distinct restored replies');
    return;
  }
  try {
    for (const tag of ['one', 'two']) {
      await select(tag, tag === 'two');
      await click(470, 591);
      assert(await desktop.type(window.window, 'paired delivery ' + tag, 25));
      await pause(420);
      const file = path(tag + '-typed');
      await shot(file);
      assert(deliveryWidth(file, scale) < 100);
      await click(1099, 661);
      await until(() => seen(tag + '-ready'), 'Start fixture ' + tag, 20000);
      // The archived row moves to Active. Wait for the send glide and any
      // title update to settle before releasing the first provider text.
      await pause(750);
      await shot(path(tag + '-ready'));
      const begin = measure ? performance.now() : 0;
      signal(tag + '-start');
      firstWidth[tag] = await painted(tag, false, begin);
      assert(seen(tag + '-sent'));
      await checkpoint(tag);
      await until(() => saved(data, tag, 'first'), 'Save partial ' + tag);
    }
    assert(savedBoth('first'));
    const deliver = async () => {
      signal('one-follow');
      signal('two-follow');
      await until(() => seen('one-filled') && seen('two-filled'), 'Both bursts');
    };
    if (measure) result.streaming = await controller.observe(pid, deliver);
    else await deliver();
    signal('one-reveal');
    const start = measure ? performance.now() : 0;
    signal('two-reveal');
    foregroundWidth = await painted('two', true, start);
    assert(seen('two-tail'));
    await until(() => seen('one-tail'), 'First background marker');
    await checkpoint('two');
    await until(() => savedBoth('tail'), 'Both pending replies have their complete markdown');
    await select('one', false, true);
    assert(savedBoth('tail'));
    for (const tag of ['one', 'two']) signal(tag + '-finish');
    await until(() => savedBoth('complete'), 'Save both final statuses');
    await shot(path('completed'));
    return result;
  } finally {
    signal('cancel');
  }
}

try {
  for (const kind of clients) {
    const lab = createNative(kind, programs, work);
    const bus = join(lab.dir, 'delivery');
    fs.mkdirSync(bus);
    fs.writeFileSync(join(bus, '.fixture'), 'paired', { flag: 'wx' });
    console.log('Profile', kind, basename(lab.dir));
    const row = await launchNative(lab, (driver) => journey(driver, bus));
    await launchNative(lab, (driver) => journey(driver, bus, true));
    rows.push(row);
    if (measure) fs.writeFileSync(join(out, 'delivery.json'), JSON.stringify(rows, null, 2));
  }
} finally {
  await controller?.close();
}
console.log('Passed', out);
