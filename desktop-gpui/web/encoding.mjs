// Build both static representations from the exact bytes hashed for
// installation. The worker verifies the decoded body in either case.
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

export function precompress(dir, file, bytes) {
  writeFileSync(join(dir, file + '.gz'), gzipSync(bytes));
  writeFileSync(
    join(dir, file + '.br'),
    brotliCompressSync(bytes, {
      params: {
        [constants.BROTLI_PARAM_QUALITY]: 6,
        [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
      },
    }),
  );
}

// Only an explicit supported coding or wildcard permits compression.
// A zero quality excludes that representation even with a wildcard.
export function representations(value, compressed) {
  const quality = new Map();
  for (const part of (value ?? '').toLowerCase().split(',')) {
    const [name, ...params] = part
      .trim()
      .split(';')
      .map((s) => s.trim());
    if (!name) continue;
    const q =
      params.length === 0
        ? 1
        : params.length === 1 && /^q=(0(\.\d{0,3})?|1(\.0{0,3})?)$/.test(params[0])
          ? Number(params[0].slice(2))
          : 0;
    quality.set(name, Math.max(q, quality.get(name) ?? 0));
  }
  const score = (name) =>
    quality.get(name) ??
    (name === 'identity'
      ? quality.get('*') === 0
        ? 0
        : Number.MIN_VALUE
      : (quality.get('*') ?? 0));
  const choices = compressed ? ['br', 'gzip', 'identity'] : ['identity'];
  return choices.filter((name) => score(name) > 0).sort((a, b) => score(b) - score(a));
}
