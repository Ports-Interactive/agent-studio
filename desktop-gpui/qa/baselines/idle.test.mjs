import assert from 'node:assert/strict';
import test from 'node:test';
import { interval } from './idle.mjs';

const sample = (Timestamp, processes) => ({
  processes: processes.map(([type, id, cpuTime]) => ({ type, id, cpuTime })),
  stats: {
    Timestamp, TaskDuration: Timestamp / 4, ScriptDuration: Timestamp / 8,
    JSHeapUsedSize: 1048576, JSHeapTotalSize: 4194304,
  },
});

test('attribute common Chromium processes, separate churn and overlap', () => {
  const a = sample(100, [
    ['browser', 1, 1], ['renderer', 2, 10], ['GPU', 3, 5],
    ['renderer', 4, 9], ['service', 6, 3], ['utility', 7, 1],
  ]);
  const b = sample(104, [
    ['browser', 1, 1], ['renderer', 4, 10], ['GPU', 3, 7],
    ['renderer', 2, 12], ['service', 6, 4], ['renderer', 8, 8],
  ]);
  assert.deepEqual(interval(a, b), {
    ms: 4000, byTypePercent: { browser: 0, renderer: 75, GPU: 50, other: 25 },
    added: 1, exited: 1, mainPercent: { TaskDuration: 25, ScriptDuration: 12.5 },
    usedHeapMiB: 1, heapMiB: 4,
  });
  assert.throws(() => interval(b, b));
  assert.throws(() => interval(a, sample(101, [['browser', 1, 1]])));
});
