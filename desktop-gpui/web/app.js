import { appearanceHost } from './appearance.js';

let installRequest;
window.addEventListener('beforeinstallprompt', (event) => {
  event.preventDefault();
  installRequest = event;
  window.dispatchEvent(new Event('resize'));
});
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
window.studioHost = {
  standalone: () => !!navigator.standalone || matchMedia('(display-mode: standalone)').matches,
  online: () => navigator.onLine,
  mobile: () => mobile,
  install() {
    if (!installRequest) return Promise.resolve(false);
    const request = installRequest;
    installRequest = undefined;
    return request.prompt().then(() => true);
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
  pick_images() {
    return new Promise((resolve, reject) => {
      const picker = document.createElement('input');
      picker.type = 'file';
      picker.multiple = true;
      picker.accept = 'image/png,image/jpeg,image/webp,image/gif';
      picker.onchange = () => Promise.all(Array.from(picker.files, async file => ({
        name: file.name, data: await file.arrayBuffer()
      }))).then(resolve, reject);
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
try {
  const { default: start } = await import('./studio.js');
  const wasm = await start();
  if (inspect) window.wasmMemory = () => wasm.memory.buffer.byteLength;
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker
      .register('./sw.js')
      .catch((error) => console.error('Offline cache unavailable', error));
  }
} catch (error) {
  console.error(error);
  failed('Agent Studio could not start.');
}
