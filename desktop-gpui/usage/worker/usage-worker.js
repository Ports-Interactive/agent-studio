// Keep JSON opaque in JavaScript. In particular, report IDs are u64 and can
// exceed the range that a JavaScript Number can preserve.
import init, { UsageWorker } from './usage.js';

let ready;
self.onmessage = async ({ data }) => {
  try {
    ready ??= init().then(() => new UsageWorker());
    const worker = await ready;
    self.postMessage(worker.exchange(data));
  } catch {
    ready = undefined;
    self.postMessage(null);
  }
};
