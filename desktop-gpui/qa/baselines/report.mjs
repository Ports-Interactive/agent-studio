// Read only complete, matched measurement series. Keep all runs including
// slow outliers and avoid treating unavailable browser counters as zero.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { out, marker } from './isolation.mjs';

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
const { rounds, runs, measured } = info;
assert(measured && rounds > 0 && runs.length === 4 * rounds);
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
        const sample = {
          ...record,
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
