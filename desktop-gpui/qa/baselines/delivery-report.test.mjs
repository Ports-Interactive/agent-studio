import assert from 'node:assert/strict';
import test from 'node:test';
import { deliveries, windowPair } from './delivery-report.mjs';

const meta = { reference: 'tauri-build-aaaaaa', prepared: 'native-pair-bbbbbb' };
const measurement = {
  live: 2,
  wallMs: 4500,
  privateMiB: 54,
  workingMiB: 72,
  cpuOneCorePercent: 107,
  cpuSystemPercent: 4,
  gpuPercent: null,
};
const sample = {
  ...meta,
  scale: 1.5,
  messages: 1994,
  'one-firstMs': 18,
  'two-firstMs': 20,
  'two-tailMs': 40,
  returnMs: 65,
  streaming: measurement,
};

test('window series rejects swapped or partial sessions and mismatched profiles', () => {
  const round = { round: 2, large: true, reverse: true };
  const run = { ...round, kind: 'delivery', name: 'stream-pair-cccccc' };
  const info = { ...meta, runs: [run] };
  const first = { ...sample, kind: 'gpui' };
  const second = { ...sample, kind: 'tauri' };
  const match = (entries) =>
    windowPair(
      info,
      (name, file) => {
        assert.equal(name, run.name);
        assert.equal(file, 'delivery.json');
        return entries;
      },
      round,
      1994,
    );
  assert.equal(match([first, second]).tauri, second);
  assert.throws(() => match([second, first]));
  assert.throws(() => match([second]));
  assert.throws(() => match([first, first]));
  for (const bad of [{ scale: 1 }, { messages: 34 }, { prepared: 'other' }, { reference: 'other' }])
    assert.throws(() => match([first, { ...second, ...bad }]));
  assert.throws(() => windowPair(info, () => [], { ...round, large: false }, 34));
});

test('compare the same response phases and preserve unavailable counters', () => {
  const browser = {
    oneFirstMs: 18,
    twoFirstMs: 20,
    twoTailMs: 40,
    returnMs: 65,
    streaming: measurement,
  };
  const values = deliveries(sample, true);
  assert.deepEqual(deliveries(browser, false), values);
  assert.equal(values.streamGpuPercent, null);
  assert.equal(values.foregroundTailMs, 40);
  assert.equal(values.streamCpuOneCorePercent, 107);
  for (const bad of [{ oneFirstMs: null }, { returnMs: Infinity }, { twoTailMs: -4 }])
    assert.throws(() => deliveries({ ...browser, ...bad }, false));
  assert.throws(() => deliveries(sample, false));
  assert.throws(() => deliveries(browser, true));
  assert.throws(() => deliveries({ ...sample, streaming: { ...measurement, live: 0 } }, true));
});
