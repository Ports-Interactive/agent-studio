// The release bundle and the isolated push-permission harness must bind
// the same page program to its exact decoded WebAssembly binary.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

export function browserEntry(bytes) {
  const digest = createHash('sha256').update(bytes).digest();
  const id = digest.toString('hex');
  const integrity = 'sha256-' + digest.toString('base64');
  const script = readFileSync(new URL('./app.js', import.meta.url), 'utf8')
    .replace('__STUDIO_WASM_ID__', id)
    .replace('__STUDIO_WASM_INTEGRITY__', integrity);
  return { id, integrity, script };
}
