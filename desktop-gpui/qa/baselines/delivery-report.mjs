import assert from 'node:assert/strict';

// The probes see different points in the delivery pipeline. Compare only
// within a platform and keep the cost of both responses in one tree sample.
export function windowPair(info, read, primary, messages) {
  const delivery = info.runs.find(
    (r) => r.kind === 'delivery' && r.round === primary.round && r.large === primary.large,
  );
  assert(delivery && delivery.reverse === primary.reverse);
  assert.match(delivery.name, /^stream-pair-[a-zA-Z0-9]{6}$/);
  const pair = read(delivery.name, 'delivery.json');
  const kinds = ['tauri', 'gpui'];
  assert.deepEqual(
    pair.map((r) => r.kind),
    primary.reverse ? kinds.reverse() : kinds,
  );
  for (const row of pair) {
    assert.equal(row.scale, 1.5);
    assert.equal(row.messages, messages);
    assert.equal(row.reference, info.reference);
    assert.equal(row.prepared, info.prepared);
  }
  return Object.fromEntries(pair.map((r) => [r.kind, r]));
}

export function deliveries(row, native) {
  const tree = row.streaming;
  assert(tree.live > 0 && tree.wallMs > 0);
  const metrics = {
    firstReplyMs: native ? row['one-firstMs'] : row.oneFirstMs,
    concurrentReplyMs: native ? row['two-firstMs'] : row.twoFirstMs,
    foregroundTailMs: native ? row['two-tailMs'] : row.twoTailMs,
    backgroundReturnMs: row.returnMs,
    streamIntervalMs: tree.wallMs,
    streamPrivateMiB: tree.privateMiB,
    streamWorkingMiB: tree.workingMiB,
    streamCpuOneCorePercent: tree.cpuOneCorePercent,
    streamCpuSystemPercent: tree.cpuSystemPercent,
  };
  for (const [key, n] of Object.entries(metrics)) {
    assert(Number.isFinite(n) && n >= 0, key);
  }
  assert(tree.gpuPercent === null || (Number.isFinite(tree.gpuPercent) && tree.gpuPercent >= 0));
  return { ...metrics, streamGpuPercent: tree.gpuPercent };
}
