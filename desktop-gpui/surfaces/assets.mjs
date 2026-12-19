// Build trusted viewer code once per target. User source is always a postMessage
// payload. No user data is written to an asset, URL or JavaScript program.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { dirname, join, resolve, relative, isAbsolute } from 'node:path';
import { rolldown } from 'rolldown';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const read = (file) => readFile(resolve(root, file), 'utf8');
const styles = "style-src 'unsafe-inline'";
const viewerPolicy = (native) =>
  [
    "default-src 'none'",
    "script-src 'self'",
    styles,
    'font-src data:',
    ...['img-src', 'media-src', 'connect-src'].map(
      (kind) => kind + (native ? " 'self'" : '') + ' data: blob:',
    ),
    "object-src 'none'",
    "frame-src 'self'",
    "form-action 'none'",
    "base-uri 'none'",
    'sandbox allow-scripts',
  ].join('; ');

export async function policies(native = false) {
  const rust = await read('src-tauri/src/artifacts.rs');
  function policy(name) {
    const matched = rust.match(new RegExp('pub const ' + name + ': &str = "([^"]+)";'));
    if (!matched || !matched[1].includes('sandbox allow-scripts')) {
      throw new Error('Review the embedded renderer CSP in src-tauri/src/artifacts.rs');
    }
    return matched[1];
  }
  return {
    'surface-preview.html': policy('FRAME_CSP'),
    'surface-page.html': policy('PAGE_CSP'),
    'surface-viewer.html': viewerPolicy(native),
  };
}

export function headers(file, policies) {
  if (!Object.hasOwn(policies, file)) return {};
  return {
    'Referrer-Policy': 'no-referrer',
    'Content-Security-Policy': policies[file],
    'Permissions-Policy':
      'camera=(), microphone=(), geolocation=(), payment=(), usb=(), clipboard-read=(), clipboard-write=()',
    'X-Content-Type-Options': 'nosniff',
  };
}

function protectedHtml(html, policy) {
  // The server and worker provide the full HTTP policy, including sandbox.
  // Static hosts without header customization retain the network policy and
  // every host always adds sandbox="allow-scripts" to each iframe.
  const content = policy
    .replace('; sandbox allow-scripts', '')
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;');
  const marker = '<meta charset="utf-8">';
  if (!html.includes(marker)) throw new Error('Review the sandbox bootstrap');
  return html.replace(
    marker,
    marker + '<meta http-equiv="Content-Security-Policy" content="' + content + '">',
  );
}

// A service worker does not control the requests of an opaque iframe. The
// application therefore fetches the trusted programs as text through its own
// worker, then mounts them as srcdoc. No document, model data, user input or
// URL ever enters these templates. A nested page inherits the outer policy
// before applying its own, so keep page and preview programs separate.
function webPages(pages, csp, viewer, css) {
  const inline = (source) =>
    source.replace(/\r\n?/g, '\n').replace(/<\/script/gi, (tag) => '<\\/' + tag.slice(2));
  const main = inline(pages['surface-viewer.js']);
  const files = inline(pages['surface-files.js']);
  const model = inline(pages['surface-model.js']);
  const shell = (policy, style, programs) =>
    protectedHtml(
      viewer
        .replace('/* inline styles */', () => style)
        .replace('<script src="./surface-viewer.js" defer></script>', '')
        .replace('</body>', () => programs + '<script>' + main + '</script></body>'),
      policy,
    );
  const page = (name) => {
    const source = JSON.stringify(pages[name]).replaceAll('<', '\\u003c');
    return shell(
      csp[name].replace("frame-src 'none'", "frame-src 'self'"),
      'body,html{margin:0;width:100%;height:100%;overflow:hidden}iframe{border:0;display:block;transform-origin:0 0}',
      '<script type="application/json" id="studio-page">' + source + '</script>',
    );
  };
  const hashes = [main, files, model].map(
    (source) => "'sha256-" + createHash('sha256').update(source).digest('base64') + "'",
  );
  return {
    'surface-page.html': page('surface-page.html'),
    'surface-preview.html': page('surface-preview.html'),
    'surface-viewer.html': shell(
      csp['surface-viewer.html']
        .replace("script-src 'self'", 'script-src ' + hashes.join(' '))
        .replace("frame-src 'self'", "frame-src 'none'"),
      css,
      '<script>' + files + '</script><!--studio-model-->',
    ),
    'surface-model.js': model,
  };
}

async function bundle(entry, name, sources) {
  const build = await rolldown({
    input: join(here, 'viewer', entry + '.ts'),
    // A native install never runs SvelteKit's code generator. These modules
    // use plain TypeScript and the explicit library alias below.
    tsconfig: false,
    platform: 'browser',
    resolve: { alias: { $lib: join(root, 'src/lib') } },
    plugins: [
      {
        name: 'studio-inline-font',
        async resolveId(id, importer) {
          // Limit the canvas presenter to the product viewer. Keep loaders
          // and the shared 1.x source on the original three.js module.
          if (id === 'three' && importer?.endsWith('model-scene.ts'))
            return join(here, 'viewer', 'model-renderer.ts');
          if (id === './link-marks') return join(here, 'viewer', 'links.ts');
          if (!id.endsWith('.woff2?inline')) return null;
          return fileURLToPath(import.meta.resolve(id.slice(0, -7))) + '?inline';
        },
        async load(id) {
          if (!id.endsWith('.woff2?inline')) return null;
          const font = await readFile(id.slice(0, -7));
          return 'export default "data:font/woff2;base64,' + font.toString('base64') + '"';
        },
      },
    ],
  });
  try {
    const { output } = await build.generate({
      format: 'iife',
      name,
      codeSplitting: false,
      minify: true,
      sourcemap: false,
    });
    if (output.length !== 1 || output[0].type !== 'chunk')
      throw new Error('Viewer must be self-contained');
    for (const id of Object.keys(output[0].modules)) {
      if (!isAbsolute(id) || id.includes('node_modules')) continue;
      if (id.endsWith('transport.ts'))
        throw new Error('Do not bundle the application transport in a viewer');
      const file = relative(here, id);
      if (file.includes('\n') || file.includes('\r')) throw new Error('Invalid module name');
      sources.add(file);
    }
    return output[0].code;
  } finally {
    await build.close();
  }
}

// The standalone service has no window or WebView. It embeds just the same
// three.js renderer for an optional, sandboxed headless browser.
export async function modelBundle(sources = new Set()) {
  return bundle('model', 'StudioModel', sources);
}

export async function buildSurfaces(target, native = false, embedded = false) {
  await mkdir(target, { recursive: true });
  const csp = await policies(native);
  const sources = new Set();
  const bootstrap = await read('src/lib/artifact-preview.html');
  const viewer = await read('desktop-gpui/surfaces/viewer/viewer.html');
  const theme = (await read('src/lib/theme.css')).replace("@import './fonts.css';", '');
  const font = async (id, family) => {
    const url = import.meta.resolve(
      '@fontsource-variable/' + id + '/files/' + id + '-latin-wght-normal.woff2',
    );
    const data = await readFile(fileURLToPath(url));
    return (
      '@font-face{font-family:"' +
      family +
      '";font-weight:100 900;font-display:swap;' +
      'src:url(data:font/woff2;base64,' +
      data.toString('base64') +
      ') format("woff2")}'
    );
  };
  const css = [
    theme,
    await font('geist', 'Geist Variable'),
    await font('geist-mono', 'Geist Mono Variable'),
    await read('desktop-gpui/surfaces/viewer/style.css'),
    await read('desktop-gpui/surfaces/viewer/audio.css'),
  ].join('\n');
  const pages = {
    'surface-preview.html': protectedHtml(bootstrap, csp['surface-preview.html']),
    'surface-page.html': protectedHtml(bootstrap, csp['surface-page.html']),
    'surface-viewer.html': protectedHtml(
      viewer.replace('/* inline styles */', css),
      csp['surface-viewer.html'],
    ),
    'surface-viewer.js': await bundle('viewer', 'StudioViewer', sources),
    'surface-files.js': await bundle('files', 'StudioFiles', sources),
    'surface-model.js': await modelBundle(sources),
  };
  const outputs = native ? pages : webPages(pages, csp, viewer, css);
  await Promise.all(
    Object.entries(outputs).map(([name, body]) => writeFile(join(target, name), body)),
  );
  if (native) {
    const entries = Object.keys(pages).map((name) => {
      const bytes = 'include_bytes!(concat!(env!("OUT_DIR"), "/' + name + '"))';
      const mime = name.endsWith('.html')
        ? 'text/html; charset=utf-8'
        : 'text/javascript; charset=utf-8';
      return (
        '"/' +
        name +
        '" => Some((' +
        bytes +
        ', "' +
        mime +
        '", ' +
        JSON.stringify(csp[name] ?? '') +
        ')),'
      );
    });
    await writeFile(
      join(target, 'assets.rs'),
      "pub fn asset(path:&str)->Option<(&'static [u8],&'static str,&'static str)>{ match path {\n" +
        entries.join('\n') +
        '\n_=>None,\n}}\n',
    );
  }
  if (native || embedded) {
    await writeFile(join(target, 'sources.txt'), [...sources].sort().join('\n'));
  }
  return Object.keys(outputs);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (!process.argv[2]) throw new Error('Pass an output folder.');
  const embedded = process.argv[3] === '--embedded';
  await buildSurfaces(resolve(process.argv[2]), !embedded, embedded);
}
