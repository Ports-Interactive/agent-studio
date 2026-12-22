// Builds the page the native window's web views hold into native/web/dist, which native/build.rs
// puts in the binary. Run it after changing native/web or what it takes from src/lib.
import { build } from 'vite';
import config from '../native/web/vite.config.mjs';

await build(config);
