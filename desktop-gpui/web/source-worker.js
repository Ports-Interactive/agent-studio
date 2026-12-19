// Keep the source opaque. Only bytes and syntax metadata cross this port.
// The worker has its own small grammar module and never loads the GPUI shell.
import init, { index_source } from './source-index.js';

self.onmessage = async ({ data: [bytes, language] }) => {
  try {
    const wasm = await fetch(new URL('./source-index_bg.wasm', import.meta.url), {
      credentials: 'omit',
    });
    if (!wasm.ok) throw new Error();
    await init({ module_or_path: wasm });
    const index = index_source(bytes, language);
    self.postMessage(index, [index.buffer]);
  } catch {
    // A blocked or stale module leaves local indexing available.
    self.postMessage(null);
  }
};
