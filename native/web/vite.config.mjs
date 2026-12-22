// Builds the page the native window's web views hold (native/src/web), from 1.x's own modules, into
// dist, which native/build.rs puts in the binary: node scripts/native-web.mjs.
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

const here = (path) => fileURLToPath(new URL(path, import.meta.url));

export default defineConfig({
  root: here('.'),
  base: './',
  configFile: false,
  logLevel: 'warn',
  resolve: { alias: { $lib: here('../../src/lib') } },
  server: { fs: { allow: [here('../..')] } },
  build: {
    outDir: here('dist'),
    emptyOutDir: true,
    target: 'chrome120',
    // The 3D library is one file, loaded only by a view that shows a model.
    chunkSizeWarningLimit: 2_000,
  },
});
