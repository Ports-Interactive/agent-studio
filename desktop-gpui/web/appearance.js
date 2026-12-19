// Thin GPUI host bridge. Only local device preferences and font bytes cross it.
const preference = 'agent-studio.theme';
const settings = 'agent-studio.appearance';
const opening = 'agent-studio.opening-looks';
const light = matchMedia('(prefers-color-scheme: light)');
const reduce = matchMedia('(prefers-reduced-motion: reduce)');
const touch = matchMedia('(pointer: coarse), (max-width: 650px)');
const files = __FONT_FILES__;
const fonts = new Map();
const cacheName = 'studio-fonts-' + new URL('./', import.meta.url).href;

async function bundledFace(name) {
  if (!Object.hasOwn(files, name)) throw new Error('Unknown font');
  const url = new URL(files[name], import.meta.url);
  const cache = await globalThis.caches?.open(cacheName).catch(() => null);
  const stored = await cache?.match(url).catch(() => null);
  if (stored) return new Uint8Array(await stored.arrayBuffer());
  const response = await fetch(url, { credentials: 'omit' });
  if (!response.ok) throw new Error('Font unavailable');
  // Keep the first chosen font even before a service worker claims this page.
  const bytes = new Uint8Array(await response.arrayBuffer());
  await cache?.put(url, new Response(bytes)).catch(() => {});
  return bytes;
}

export const appearanceHost = {
  system_light: () => light.matches,
  system_reduce: () => reduce.matches,
  touch_controls: () => touch.matches,
  async copy_theme(text) {
    await navigator.clipboard.writeText(text);
  },
  page_theme(base, background, ink) {
    const root = document.documentElement;
    root.dataset.theme = base;
    root.style.colorScheme = base;
    root.style.setProperty('--bg', background);
    root.style.setProperty('--boot-ink', ink);
    document.querySelector('meta[name="theme-color"]').content = background;
  },
  read_appearance() {
    let mode = 'dark';
    let value;
    try {
      mode = localStorage.getItem(preference) ?? mode;
      value = JSON.parse(localStorage.getItem(settings) ?? 'null');
    } catch {
      // The same fallback covers private browsing and a damaged settings file.
    }
    return JSON.stringify({ mode, settings: value });
  },
  store_appearance(json) {
    try {
      const saved = JSON.parse(json);
      if (saved.settings) localStorage.setItem(settings, JSON.stringify(saved.settings));
      else localStorage.removeItem(settings);
      localStorage.setItem(preference, saved.mode);
      localStorage.setItem(opening, JSON.stringify(saved.opening));
      return true;
    } catch {
      return false;
    }
  },
  observe_appearance(changed) {
    let pending;
    const update = () => changed(false);
    light.addEventListener('change', update);
    reduce.addEventListener('change', update);
    touch.addEventListener('change', update);
    addEventListener('storage', (event) => {
      if (event.key !== null && event.key !== preference && event.key !== settings) return;
      clearTimeout(pending);
      pending = setTimeout(() => changed(true), 0);
    });
  },
  can_list_fonts: () => typeof window.queryLocalFonts === 'function',
  has_dropper: () => typeof window.EyeDropper === 'function',
  async pick_color() {
    return (await new window.EyeDropper().open()).sRGBHex;
  },
  async measured_fonts() {
    // The same named families and width test as 1.x. Measuring text
    // asks Canvas what it can draw, without requesting a directory or
    // reading a font file. Yield between batches on slower phones.
    const text = [
      'Aptos', 'Arial', 'Avenir Next', 'Bahnschrift', 'Baskerville', 'Calibri', 'Cambria',
      'Candara', 'Cantarell', 'Charter', 'Constantia', 'Corbel', 'DejaVu Sans', 'DejaVu Serif',
      'Fira Sans', 'Futura', 'Georgia', 'Gill Sans', 'Helvetica Neue', 'Hoefler Text',
      'IBM Plex Sans', 'Iowan Old Style', 'Lato', 'Liberation Sans', 'Liberation Serif',
      'New York', 'Noto Sans', 'Noto Serif', 'Open Sans', 'Optima', 'Palatino',
      'Palatino Linotype', 'Roboto', 'SF Pro', 'Segoe UI', 'Segoe UI Variable', 'Seravek',
      'Sitka', 'Tahoma', 'Times New Roman', 'Trebuchet MS', 'Ubuntu', 'Verdana',
    ];
    const code = [
      'Andale Mono', 'Cascadia Code', 'Cascadia Mono', 'Consolas', 'Courier New',
      'DejaVu Sans Mono', 'Droid Sans Mono', 'Hack', 'IBM Plex Mono', 'Inconsolata', 'Iosevka',
      'Liberation Mono', 'Lucida Console', 'Menlo', 'Monaco', 'Noto Sans Mono', 'PT Mono',
      'Roboto Mono', 'SF Mono', 'Source Code Pro', 'Ubuntu Mono', 'Victor Mono',
    ];
    const ctx = document.createElement('canvas').getContext('2d');
    if (!ctx) return '{}';
    const width = (stack) => {
      ctx.font = '72px ' + stack;
      return ctx.measureText('mmMwWLliI10Oo&@').width;
    };
    const fallbacks = ['monospace', 'serif', 'sans-serif'].map((name) => [name, width(name)]);
    const available = Object.create(null);
    let now = performance.now();
    for (const family of [...text, ...code]) {
      if (fallbacks.some(([name, basis]) => width('"' + family + '", ' + name) !== basis))
        available[family] = code.includes(family);
      if (performance.now() - now > 4) {
        await new Promise(requestAnimationFrame);
        now = performance.now();
      }
    }
    return JSON.stringify(available);
  },
  async device_fonts() {
    // Query only after a click, keep the handles in this tab and never cache
    // bytes from device fonts. Monospace choices mirror the desktop filter.
    const canvas = document.createElement('canvas').getContext('2d');
    for (const face of await window.queryLocalFonts()) {
      if (!fonts.has(face.family) || /^(regular|normal|book)$/i.test(face.style)) {
        fonts.set(face.family, face);
      }
    }
    const families = Object.create(null);
    for (const family of fonts.keys()) {
      canvas.font = '32px ' + JSON.stringify(family) + ', sans-serif';
      const widths = ['i', 'W', '0'].map((ch) => canvas.measureText(ch).width);
      families[family] = widths.every((width) => width === widths[0]);
    }
    return JSON.stringify(families);
  },
  async load_face(name, device) {
    if (!device) return bundledFace(name);
    const face = fonts.get(name);
    if (!face) throw new Error('Font unavailable');
    return new Uint8Array(await (await face.blob()).arrayBuffer());
  },
  font_bytes: (bytes) => bytes,
};
