// Isolated Chromium diagnostic. Capture only own-process CPU categories,
// selected duration counters and allocation sizes. Never inspect a command
// line, request, profile path, trace, frame content or session identifier.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

const main = [
  'TaskDuration', 'ScriptDuration', 'LayoutDuration',
  'RecalcStyleDuration', 'V8CompileDuration', 'TaskOtherDuration',
];
const known = new Set(['browser', 'renderer', 'GPU', 'utility', 'network.mojom.NetworkService']);
const round = (v) => Math.round(v * 100) / 100;

export function interval(a, b) {
  const elapsed = b.stats.Timestamp - a.stats.Timestamp;
  assert(elapsed > 0);
  const byType = new Map();
  const initial = new Map(a.processes.map((p) => [p.id, p]));
  let added = 0;
  for (const p of b.processes) {
    const old = initial.get(p.id);
    if (!old || old.type !== p.type) {
      added++;
      continue;
    }
    initial.delete(p.id);
    const type = known.has(p.type) ? p.type : 'other';
    byType.set(type, (byType.get(type) ?? 0) + (p.cpuTime - old.cpuTime));
  }
  assert(byType.has('browser') && byType.has('renderer'));
  const duration = (name) => b.stats[name] - a.stats[name];
  const percent = (s) => round(100 * s / elapsed);
  return {
    ms: round(elapsed * 1000),
    byTypePercent: Object.fromEntries([...byType].map(([key, s]) => [key, percent(s)])),
    added,
    exited: initial.size,
    mainPercent: Object.fromEntries(
      main.filter((k) => Number.isFinite(duration(k))).map((k) => [k, percent(duration(k))]),
    ),
    usedHeapMiB: round(b.stats.JSHeapUsedSize / 1048576),
    heapMiB: round(b.stats.JSHeapTotalSize / 1048576),
  };
}

export async function idleDetail({ browser, cdp, controller, pid, page }) {
  assert(process.argv.includes('--measure'), 'Requires a measurement reservation');
  const processSession = await browser.newBrowserCDPSession();
  await cdp.send('Performance.enable');
  try {
    const snapshot = async () => {
      const [{ processInfo }, { metrics }] = await Promise.all([
        processSession.send('SystemInfo.getProcessInfo'),
        cdp.send('Performance.getMetrics'),
      ]);
      const stats = Object.fromEntries(metrics.map(({ name, value }) => [name, value]));
      for (const k of ['Timestamp', 'TaskDuration', 'JSHeapUsedSize', 'JSHeapTotalSize'])
        assert(Number.isFinite(stats[k]), 'Missing Chromium metric ' + k);
      return { processes: processInfo, stats };
    };
    const records = [];
    // Include both standard intervals and two later independent samples.
    // In particular, identify renderer work on the first quiet interval.
    for (const wait of [0, 3500, 3500, 6400]) {
      await pause(wait);
      const start = await page.evaluate(() => window.paintActivity());
      const before = await snapshot();
      const tree = await controller.observe(pid);
      const sample = interval(before, await snapshot());
      const end = await page.evaluate(() => window.paintActivity());
      const frames = end.requested - start.requested;
      const draws = end.drawing - start.drawing;
      assert(frames >= 0 && draws >= 0, 'The measured document was replaced');
      records.push({ ...sample, frames, draws, tree });
    }
    return records;
  } finally {
    await cdp.send('Performance.disable');
    await processSession.detach();
  }
}
