// Read only complete, matched measurement series. Keep all runs including
// slow outliers and avoid treating unavailable browser counters as zero.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { out, marker } from './isolation.mjs';
import { deliveries, windowPair } from './delivery-report.mjs';

function read(folder, file) {
  const root = join(out, folder);
  const path = join(root, file);
  assert.equal(realpathSync.native(path), path);
  assert.equal(readFileSync(join(root, '.studio-reference'), 'utf8'), marker);
  return JSON.parse(readFileSync(path, 'utf8'));
}

function stats(values) {
  const a = values.filter((v) => v !== null);
  if (!a.length) return { n: 0 };
  assert(a.every((v) => Number.isFinite(v) && v >= 0));
  a.sort((x, y) => x - y);
  const n = a.length;
  return {
    n,
    median: (a[(n - 1) >> 1] + a[n >> 1]) / 2,
    p95: a[Math.ceil(0.95 * n) - 1],
    min: a[0],
    max: a.at(-1),
  };
}

function intervals(values) {
  assert(values.length >= 2);
  return values.slice(1).map((v, i) => v - values[i]);
}
const mib = (b) => b / (1024 * 1024);
const id = process.argv[2];
assert.match(id, /^series-[A-Za-z0-9]{6}$/);
const info = read(id, 'series.json');
const { rounds, runs, measured, streaming = false } = info;
assert(measured && rounds > 0 && runs.length === (streaming ? 6 : 4) * rounds);
assert.equal(new Set(runs.map((r) => r.name)).size, runs.length);
const rows = [];
const data = {};
for (const messages of [34, 1994]) {
  const groups = {};
  for (const kind of ['native', 'web']) {
    for (let round = 1; round <= rounds; round++) {
      const native = kind === 'native';
      const run = runs.find(
        (r) => r.kind === kind && r.round === round && r.large === (messages === 1994),
      );
      assert(run && run.reverse === (round % 2 === 0));
      assert.match(run.name, native ? /^native-pair-[a-zA-Z0-9]{6}$/ : /^web-pair-[a-zA-Z0-9]{6}$/);
      const pair = read(run.name, native ? 'windows.json' : 'browsers.json');
      if (native) {
        assert.equal(pair.prepared, info.prepared);
        assert.equal(pair.reference, info.reference);
      }
      const delivery = native && streaming && windowPair(info, read, run, messages);
      const set = native
        ? ['tauri', 'gpui']
        : ['chromium-svelte', 'chromium-gpui', 'webkit-svelte', 'webkit-gpui'];
      assert.equal(pair.records.length, 4);
      for (const name of set) {
        const selected = pair.records.filter((r) => (native ? r.kind : r.id) === name);
        assert.equal(selected.length, native ? 2 : 1);
        assert(selected.every((r) => r.messages === messages && r.bytes === pair.records[0].bytes));
        const fresh = selected[0];
        const warm = selected.at(-1);
        const record = native
          ? {
              firstWindowMs: fresh.shownMs,
              nextWindowMs: warm.shownMs,
              firstReadyMs: fresh.welcomeMs,
              nextReadyMs: warm.welcomeMs,
              firstChatMs: fresh.chatMs,
              nextChatMs: warm.chatMs,
              otherChatMs: warm.secondMs,
              restoreChatMs: warm.restoredMs,
              inputMs: fresh.typed.changesMs,
              captureMs: warm.wheel.captureMs,
              firstMotionMs: warm.wheel.changesMs[0],
              motionGapMs: intervals(warm.wheel.changesMs),
              wheelDeliveryMs: intervals(warm.wheel.wheelMs),
              backgroundPrivateMiB: warm.minimized.privateMiB,
              backgroundWorkingMiB: warm.minimized.workingMiB,
              backgroundCpuOneCorePercent: warm.minimized.cpuOneCorePercent,
              backgroundCpuSystemPercent: warm.minimized.cpuSystemPercent,
              backgroundGpuPercent: warm.minimized.gpuPercent,
            }
          : {
              firstReadyMs: fresh.login.readyMs,
              installStaticMiB: fresh.installed.withoutLength ? null : mib(fresh.installed.bytes),
              allStaticMiB: fresh.total.withoutLength ? null : mib(fresh.total.bytes),
              wasmResponses: fresh.total.mainWasm,
              nextReadyMs: fresh.warm.readyMs,
              nextChatMs: fresh.openMs,
              otherChatMs: fresh.secondMs,
              restoreChatMs: fresh.returnMs,
              inputMs: fresh.keys,
              ...(fresh.swipe ? { animationGapMs: fresh.swipe.frames } : {}),
              ...(fresh.v8
                ? {
                    jsHeapMiB: mib(fresh.v8.usedSize),
                    ...(Number.isFinite(fresh.v8.backingStorageSize)
                      ? { backingStorageMiB: mib(fresh.v8.backingStorageSize) }
                      : {}),
                  }
                : {}),
              ...(fresh.login.transferred > 0
                ? { firstTransferMiB: mib(fresh.login.transferred) }
                : {}),
              ...(fresh.login.decoded > 0 ? { firstDecodedMiB: mib(fresh.login.decoded) } : {}),
            };
        if (native)
          assert(!fresh.warm && warm.warm && fresh.scale === warm.scale && fresh.scale === 1.5);
        const idle = warm.idle;
        assert(idle.live > 0 && idle.wallMs >= 3900);
        const settled = warm.settled;
        if (settled) assert(settled.live > 0 && settled.wallMs >= 3900);
        const sample = {
          ...record,
          ...(settled ? {
            settledPrivateMiB: settled.privateMiB,
            settledWorkingMiB: settled.workingMiB,
            settledCpuOneCorePercent: settled.cpuOneCorePercent,
            settledCpuSystemPercent: settled.cpuSystemPercent,
            settledGpuPercent: settled.gpuPercent,
            settledProcesses: settled.live,
          } : {}),
          ...(streaming ? deliveries(native ? delivery[name] : warm.delivery, native) : {}),
          privateMiB: idle.privateMiB,
          workingMiB: idle.workingMiB,
          cpuOneCorePercent: idle.cpuOneCorePercent,
          cpuSystemPercent: idle.cpuSystemPercent,
          gpuPercent: idle.gpuPercent,
          processes: idle.live,
        };
        const target = (native ? 'windows-' : '') + name;
        const aggregated = (groups[target] ??= {});
        for (const [k, value] of Object.entries(sample))
          (aggregated[k] ??= []).push(...[value].flat());
      }
    }
  }
  data[messages] = {};
  for (const [target, group] of Object.entries(groups)) {
    const metrics = {};
    for (const [metric, values] of Object.entries(group)) {
      const s = stats(values);
      metrics[metric] = s;
      rows.push([
        messages,
        target,
        metric,
        s.n,
        ...[s.median, s.p95, s.min, s.max].map((x) => x?.toFixed(4)),
      ]);
    }
    data[messages][target] = metrics;
  }
}
const path = join(out, id);
writeFileSync(join(path, 'summary.json'), JSON.stringify(data, null, 2) + '\n');
writeFileSync(
  join(path, 'measurements.csv'),
  [
    'Messages,Client,Metric,Samples,Median,p95,Minimum,Maximum',
    ...rows.map((row) => row.join(',')),
  ].join('\n') + '\n',
);
console.log('Summarized all', runs.length, 'pairs', path);

const names = {
  'windows-tauri': 'Windows 1.x',
  'windows-gpui': 'Windows GPUI',
  'chromium-svelte': 'Chromium Svelte',
  'chromium-gpui': 'Chromium GPUI',
  'webkit-svelte': 'WebKit Svelte',
  'webkit-gpui': 'WebKit GPUI',
};
const mm = (stats, n = 1) => (stats?.n ? stats.median.toFixed(n) : '—');
const range = (stats) => (stats?.n ? stats.min.toFixed(1) + '–' + stats.max.toFixed(1) : '—');
const tails = (stats) => (stats?.n ? mm(stats) + ' / ' + stats.p95.toFixed(1) : '—');
const row = (cells) => '| ' + cells.join(' | ') + ' |';
function table(headers, wanted, values) {
  const lines = [
    row(['Client', 'Messages', ...headers]),
    row(['---', ...Array(headers.length + 1).fill('---:')]),
  ];
  for (const [length, results] of Object.entries(data)) {
    for (const name of Object.keys(names).filter(wanted)) {
      const metrics = results[name];
      const fields = values(metrics);
      assert.equal(fields.length, headers.length);
      lines.push(row([names[name], length, ...fields]));
    }
  }
  return lines.join('\n');
}
const windows = (name) => name.startsWith('windows');
const browser = (name) => !windows(name);
const every = () => true;
const launch = table(
  ['Show', 'Ready', 'Reopen', 'Ready again', 'Open', 'Open again', 'Switch', 'Return'],
  windows,
  (m) =>
    [
      m.firstWindowMs,
      m.firstReadyMs,
      m.nextWindowMs,
      m.nextReadyMs,
      m.firstChatMs,
      m.nextChatMs,
      m.otherChatMs,
      m.restoreChatMs,
    ].map((s) => mm(s)),
);
const web = table(
  [
    'Sign in',
    'Restored editor',
    'Open',
    'Switch',
    'Return',
    'Input median / p95',
    'Swipe median / p95',
  ],
  browser,
  (m) => [
    ...[m.firstReadyMs, m.nextReadyMs, m.nextChatMs, m.otherChatMs, m.restoreChatMs].map((s) =>
      mm(s),
    ),
    tails(m.inputMs),
    tails(m.animationGapMs),
  ],
);
const bytes = table(
  ['First load MiB', 'Through install MiB', 'Full session MiB', 'Main module responses'],
  browser,
  (m) => [
    mm(m.firstTransferMiB, 2),
    mm(m.installStaticMiB, 2),
    mm(m.allStaticMiB, 2),
    mm(m.wasmResponses, 0),
  ],
);
const idle = table(
  ['Processes', 'Private MiB', 'Working set MiB', 'CPU, one core %', 'CPU, system %', 'GPU %'],
  every,
  (m) => [
    mm(m.processes, 0),
    mm(m.privateMiB),
    mm(m.workingMiB),
    mm(m.cpuOneCorePercent, 2),
    mm(m.cpuSystemPercent, 3),
    mm(m.gpuPercent, 2),
  ],
);
const settled = table(
  ['Processes', 'Private MiB', 'Working set MiB', 'CPU, one core %', 'CPU, system %', 'GPU %'],
  every,
  (m) => [
    mm(m.settledProcesses, 0),
    mm(m.settledPrivateMiB),
    mm(m.settledWorkingMiB),
    mm(m.settledCpuOneCorePercent, 2),
    mm(m.settledCpuSystemPercent, 3),
    mm(m.settledGpuPercent, 2),
  ],
);
const hidden = table(
  ['Private MiB', 'Working set MiB', 'CPU, one core %', 'CPU, system %', 'GPU %'],
  windows,
  (m) => [
    mm(m.backgroundPrivateMiB),
    mm(m.backgroundWorkingMiB),
    mm(m.backgroundCpuOneCorePercent, 2),
    mm(m.backgroundCpuSystemPercent, 3),
    mm(m.backgroundGpuPercent, 2),
  ],
);
const motion = table(
  ['Typed', 'Scroll onset', 'Wheel intervals', 'Visible changes', 'Capture cost'],
  windows,
  (m) => [
    tails(m.inputMs),
    mm(m.firstMotionMs),
    tails(m.wheelDeliveryMs),
    tails(m.motionGapMs),
    tails(m.captureMs),
  ],
);
const spread = table(
  ['First load', 'Warm load', 'Open', 'Return', 'Private memory MiB'],
  every,
  (m) => [m.firstReadyMs, m.nextReadyMs, m.nextChatMs, m.restoreChatMs, m.privateMiB].map(range),
);
const responses = streaming ? [
  '## Windows concurrent delivery in milliseconds',
  arrival(windows),
  '## Browser concurrent delivery in milliseconds',
  arrival(browser),
  '## Process trees during two simultaneous replies',
  table(
    ['Interval ms', 'Private MiB', 'Working set MiB', 'CPU, one core %', 'CPU, system %', 'GPU %'],
    every,
    (m) => [
      mm(m.streamIntervalMs),
      mm(m.streamPrivateMiB),
      mm(m.streamWorkingMiB),
      mm(m.streamCpuOneCorePercent, 2),
      mm(m.streamCpuSystemPercent, 3),
      mm(m.streamGpuPercent, 2),
    ],
  ),
] : [];
function arrival(wanted) {
  return table(
    ['First reply', 'Second reply', 'Foreground tail', 'Return to first'],
    wanted,
    (m) => [m.firstReplyMs, m.concurrentReplyMs, m.foregroundTailMs, m.backgroundReturnMs].map((s) => mm(s)),
  );
}
const content = [
  '## Windows opening and navigation in milliseconds',
  launch,
  '## Windows input and scrolling in milliseconds',
  motion,
  '## Phone browser opening, input and scrolling in milliseconds',
  web,
  '## Public response bodies',
  bytes,
  '## Visible process trees, first four seconds after a 1.8 s pause',
  idle,
  '## Same visible process trees, four seconds after a further 3.5 s pause',
  settled,
  '## Minimized Windows process trees',
  hidden,
  ...responses,
  '## Observed ranges across rounds',
  spread,
].join('\n\n');
writeFileSync(join(path, 'tables.md'), content + '\n');
