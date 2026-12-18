// Static page and worker glue. Never include environment variables, user
// content, a registration, a push key or a session in either bundle.
import { rolldown } from 'rolldown';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';

export function integrity(name, bytes) {
  // The Viewer publishes a flat static directory. Refuse URLs, query
  // parameters, private APIs and accidental worker/self inclusions.
  if (!/^[\w.-]+\.(html|js|wasm|png|webmanifest)$/.test(name) || name === 'sw.js')
    throw Error('Invalid shell resource.');
  return 'sha256-' + createHash('sha256').update(bytes).digest('base64');
}

export function includePush(args = process.argv.slice(2), override = process.env.STUDIO_GPUI_PUSH) {
  if (override === undefined) return args.includes('--release');
  if (override === '0' || override === '1') return override === '1';
  throw Error('Use STUDIO_GPUI_PUSH=0 or STUDIO_GPUI_PUSH=1.');
}

async function bundle(file, enabled) {
  const build = await rolldown({
    input: fileURLToPath(new URL('./web/' + file + '.ts', import.meta.url)),
    tsconfig: false,
    platform: 'browser',
    transform: { define: { __STUDIO_PUSH__: String(enabled) } },
  });
  try {
    const { output } = await build.generate({
      format: 'iife',
      codeSplitting: false,
      minify: true,
      sourcemap: false,
    });
    if (
      output.length !== 1 ||
      output[0].type !== 'chunk' ||
      output[0].imports.length ||
      output[0].dynamicImports.length ||
      output[0].code.includes('__STUDIO_PUSH__')
    )
      throw Error('Build the Viewer notification bridge as a static program.');
    return ';\n' + output[0].code + ';\n';
  } finally {
    await build.close();
  }
}

export async function buildAlerts(enabled = false) {
  if (typeof enabled !== 'boolean') throw Error('Invalid Viewer build mode.');
  const page = await bundle('page', enabled);
  const worker = enabled ? await bundle('worker', true) : '';
  return { page, worker };
}
