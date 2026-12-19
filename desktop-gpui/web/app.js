import { appearanceHost } from './appearance.js';

let installRequest;
let installed = false;
let viewerChanged = () => {};
window.addEventListener('beforeinstallprompt', (event) => {
  event.preventDefault();
  if (installed) return;
  installRequest = event;
  viewerChanged('available');
});
window.addEventListener('appinstalled', () => {
  installed = true;
  installRequest = undefined;
  viewerChanged('installed');
});
for (const event of ['online', 'offline']) {
  window.addEventListener(event, () => viewerChanged(event));
}
const boot = document.getElementById('boot');
const preview = document.getElementById('chart');
const inspect = ['localhost','127.0.0.1','[::1]'].includes(location.hostname) && new URLSearchParams(location.search).has('qa');

function failed(message) {
  boot.querySelector('span').textContent = message;
  const reload = boot.querySelector('button');
  reload.hidden = false;
  reload.onclick = () => location.reload();
  if (!boot.isConnected) document.body.append(boot);
}
const graphics = new MutationObserver(() => {
  const error = document.querySelector('body > p');
  if (error?.textContent.startsWith('Failed to initialize browser graphics')) {
    graphics.disconnect();
    failed('Graphics unavailable. Enable WebGPU or WebGL 2.');
  }
});
graphics.observe(document.body, { childList: true });

const mobile = /Android|iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent) ||
  (/Mac/i.test(navigator.platform) && navigator.maxTouchPoints > 1);
let acceptFiles = false, acceptPaste = false, session = 0, drag = false;
let notifyFiles = () => {};
function dragging(active) {
  if (active === drag) return;
  drag = active;
  notifyFiles(session, active ? 'over' : 'leave', []);
}
for (const kind of ['dragenter', 'dragover', 'drop']) {
  window.addEventListener(kind, (event) => {
    if (!event.dataTransfer?.types.includes('Files')) return;
    // Never let a dropped file replace this page, even at the login screen.
    event.preventDefault();
    event.stopImmediatePropagation();
    if (kind === 'drop') {
      dragging(false);
      if (acceptFiles) notifyFiles(session, 'drop', [...event.dataTransfer.files]);
    } else {
      event.dataTransfer.dropEffect = acceptFiles ? 'copy' : 'none';
      dragging(acceptFiles);
    }
  }, true);
}
window.addEventListener('dragleave', (event) => {
  if (!event.relatedTarget) dragging(false);
}, true);
window.addEventListener('dragend', () => dragging(false));
window.addEventListener('blur', () => dragging(false));
window.addEventListener('keydown', (e) => { if (e.key === 'Escape') dragging(false); }, true);
window.addEventListener('paste', (event) => {
  if (!acceptPaste || !event.clipboardData) return;
  const files = [...event.clipboardData.files].filter(file => file.type.startsWith('image/'));
  if (!files.length) return;
  event.preventDefault();
  event.stopImmediatePropagation();
  notifyFiles(session, 'paste', files);
}, true);
window.studioHost = {
  download_text(name, source, type) {
    const url = URL.createObjectURL(new Blob([source], { type }));
    const link = document.createElement('a');
    link.download = name;
    link.href = url;
    document.body.append(link);
    try { link.click(); }
    finally {
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 60000);
    }
  },
  observe_viewer(callback) {
    viewerChanged = callback;
  },
  standalone: () =>
    installed || !!navigator.standalone || matchMedia('(display-mode: standalone)').matches,
  online: () => navigator.onLine,
  mobile: () => mobile,
  async install() {
    if (!installRequest || installed) return false;
    const request = installRequest;
    installRequest = undefined;
    // The prompt opening and the user's choice can resolve separately.
    await Promise.all([request.prompt(), request.userChoice]);
    return true;
  },
  async has_installer() {
    if (mobile) return false;
    const response = await fetch('/downloads/manifest.json', {
      credentials: 'omit', cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(10000)
    });
    if (!response.ok) throw new Error('Desktop downloads unavailable.');
    const value = await response.json();
    if (typeof value?.windows !== 'boolean') throw new Error('Desktop downloads unavailable.');
    return value.windows;
  },
  windows_download() {
    if (mobile) return;
    const link = document.createElement('a');
    link.href = '/downloads/agent-studio-windows-x64-setup.exe';
    link.download = 'agent-studio-windows-x64-setup.exe';
    link.click();
  },
  observe_files(callback) {
    notifyFiles = callback;
  },
  accept_files(current, enabled, paste) {
    if (!enabled || session !== current) dragging(false);
    session = current;
    acceptFiles = enabled;
    acceptPaste = paste;
  },
  async read_image(file) {
    const url = URL.createObjectURL(file);
    try {
      const preview = new Image();
      preview.src = url;
      await preview.decode();
    } finally {
      URL.revokeObjectURL(url);
    }
    return file.arrayBuffer();
  },
  choose_images() {
    return new Promise((resolve) => {
      const picker = document.createElement('input');
      picker.type = 'file';
      picker.multiple = true;
      picker.accept = 'image/png,image/jpeg,image/webp';
      picker.onchange = () => resolve([...picker.files]);
      picker.oncancel = () => resolve([]);
      picker.click();
    });
  },
  demo: () => new URLSearchParams(location.search).get('demo') === '1',
  ...appearanceHost,
  inspecting: () => inspect,
  frame(snapshot) {
    if (inspect) window.studioFrame = JSON.parse(snapshot);
  },
  ready() {
    graphics.disconnect();
    window.studioHost.ready = () => {};
    requestAnimationFrame(() => {
      boot.remove();
      document.documentElement.dataset.ready = 'true';
    });
  },
  set_chart(html) {
    // Only the embedded chart template and aggregate counts reach this frame.
    preview.srcdoc = html;
  },
  chart(x, y, width, height) {
    preview.hidden = width <= 0 || height <= 0;
    Object.assign(preview.style, {
      left: x + 'px',
      top: y + 'px',
      width: width + 'px',
      height: height + 'px',
    });
  },
  open_transcript() {
    return new Promise((resolve) => {
      const picker = document.createElement('input');
      picker.type = 'file';
      picker.accept = '.json,application/json';
      picker.onchange = () => resolve(picker.files[0]?.text());
      picker.oncancel = () => resolve(null);
      picker.click();
    });
  },
};
// The first document starts before it has a controller. Offer its
// verified public binary to the installer, without making the interface
// wait for disk IO. The service worker independently checks its digest.
const scope = new URL('./', import.meta.url);
const bootstrap = 'studio-bootstrap-' + scope.href;
const wasmUrl = new URL('studio_bg.wasm?v=__STUDIO_WASM_ID__', scope);
const register = 'serviceWorker' in navigator && !scope.pathname.startsWith('/v1/');
const stage = register && !navigator.serviceWorker.controller && 'caches' in window;
async function install(copy) {
  await copy;
  try {
    const registration = await navigator.serviceWorker.register('./sw.js');
    if (registration.installing) return;
  } catch (error) {
    console.error('Offline cache unavailable', error);
  }
  if (copy) await caches.delete(bootstrap).catch(() => {});
}

try {
  const [{ default: start }, moduleResponse] = await Promise.all([
    import('./studio.js'),
    fetch(wasmUrl, {
      mode: 'same-origin',
      credentials: 'omit',
      redirect: 'error',
      ...(stage ? { integrity: '__STUDIO_WASM_INTEGRITY__' } : {}),
    }),
  ]);
  if (moduleResponse.status !== 200) throw Error('WebAssembly module unavailable.');
  let copy;
  if (stage && moduleResponse.url === wasmUrl.href &&
      !/\b(?:private|no-store)\b/i.test(moduleResponse.headers.get('Cache-Control') ?? '')) {
    const binary = moduleResponse.clone();
    copy = caches.open(bootstrap).then(cache => cache.put(wasmUrl, binary)).catch(() => {});
  }
  if (register) void install(copy);
  const wasm = await start({ module_or_path: moduleResponse });
  if (inspect) window.wasmMemory = () => wasm.memory.buffer.byteLength;
} catch (error) {
  console.error(error);
  failed('Agent Studio could not start.');
}
