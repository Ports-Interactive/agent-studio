// Builds the page the native window's web views hold (native/src/web), from 1.x's own modules, into
// dist, which native/build.rs puts in the binary: node scripts/native-web.mjs.
import { fileURLToPath } from 'node:url';

/** @param {string} path */
const here = (path) => fileURLToPath(new URL(path, import.meta.url));

/** @type {import('vite').InlineConfig} */
const config = {
  root: here('.'),
  base: './',
  configFile: false,
  logLevel: 'warn',
  resolve: { alias: { $lib: here('../../src/lib') } },
  server: { fs: { allow: [here('../..')] } },
  build: {
    outDir: here('dist'),
    emptyOutDir: true,
    // WebView2 on Windows, and on a Mac the WebKit of its system, of macOS 11 at the oldest (src/older.js).
    target: process.platform === 'darwin' ? 'safari14' : 'chrome120',
    // The 3D library is one file, loaded only by a view that shows a model.
    chunkSizeWarningLimit: 2_000,
  },
};
export default config;
