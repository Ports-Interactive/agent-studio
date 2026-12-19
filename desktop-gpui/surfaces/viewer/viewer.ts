// Trusted viewer. The application never handles a message from the untrusted
// child directly. Only a saved screen receives the studio bridge.
import { pageScrollReport, type PageScroll } from '../../../src/lib/page-scroll';
import { visualizationPreview } from '../../../src/lib/visualization-preview';
import { screenPreview } from '../../../src/lib/screen-preview';
import { screenCall, screenReply, screenTheme } from '../../../src/lib/screens';
import type { FrameLook } from '../../../src/lib/frame-look';
import type { SentFiles } from '../../../src/lib/sent-files';
import type { Lighting } from '../../../src/lib/model-scene';
import type { API, FileBrowser } from './files';

type Look = FrameLook & { scale?: number };
type Content =
  | { kind: 'artifact'; source: string }
  | { kind: 'visual'; source: string }
  | { kind: 'render'; format: 'glb' | 'gltf' | 'fbx' | 'obj' | 'stl' }
  | {
      kind: 'screen';
      html: string;
      id: string;
      title: string;
      values: Record<string, unknown>;
      shell: 'powershell' | 'bash';
    }
  | { kind: 'files'; group: SentFiles; inline: boolean; selected: number; sequence?: [number, number] };
type Presentation = {
  type: 'display';
  content: Content;
  scroll: PageScroll[];
  look: Look;
  stream: boolean;
  lighting?: Lighting;
};
type Response = { type: 'reply'; id: number; result: { Ok: unknown } | { Err: string } };
type Message =
  | Presentation
  | Response
  | { type: 'appearance'; look: Look }
  | { type: 'light'; mode: Lighting }
  | { type: 'pause' }
  | { type: 'fileView'; inline: boolean; sequence: [number, number] | null }
  | { type: 'visibility'; visible: boolean };
type Webview = {
  postMessage(data: string): void;
  addEventListener(name: 'message', callback: (event: MessageEvent) => void): void;
};
declare global {
  interface Window {
    chrome?: { webview?: Webview };
    StudioFiles: typeof import('./files');
    StudioModel: typeof import('./model');
  }
}

const native =
  window === parent && location.hostname === 'studio-surface.localhost'
    ? window.chrome?.webview
    : undefined;
const token = native ? location.hash.slice(1) : window.name;
if (!native && window !== parent) window.name = '';
const sandbox = document.getElementById('studio-page')?.textContent;
const valid = /^[0-9a-f]{32}$/.test(token) && (native || window !== parent);
let page: Presentation | undefined;
let child: HTMLIFrameElement | undefined;
let files: FileBrowser | undefined;
let generation = '';
let displayed = false;
let counter = 0;
let visible = true;
const pending = new Map<
  number,
  { accept: (value: unknown) => void; reject: (reason: Error) => void }
>();

function emit(event: Record<string, unknown>) {
  if (!valid) return;
  const text = JSON.stringify({ ...event, token });
  if (native) native.postMessage(text);
  else parent.postMessage(text, '*');
}

function error(cause: unknown) {
  emit({
    type: 'error',
    message: cause instanceof Error ? cause.message : 'Could not show this page.',
  });
}
function respond(call: Record<string, unknown>): Promise<unknown> {
  return new Promise((accept, reject) => {
    const id = ++counter;
    pending.set(id, { accept, reject });
    emit({ type: 'call', id, call });
  });
}
function ready() {
  if (displayed) return;
  displayed = true;
  emit({ type: 'ready' });
}
function nonce() {
  return Array.from(crypto.getRandomValues(new Uint8Array(24)), (n) =>
    n.toString(16).padStart(2, '0'),
  ).join('');
}

function receiveChild(event: MessageEvent) {
  if (
    !child ||
    event.source !== child.contentWindow ||
    event.origin !== 'null' ||
    !page ||
    !generation
  )
    return;
  const data = event.data;
  const content = page.content;
  if (
    content.kind === 'visual' &&
    data?.type === 'studio-visualization-size' &&
    data.token === generation &&
    typeof data.height === 'number' &&
    Number.isFinite(data.height) &&
    data.height >= 0
  ) {
    emit({ type: 'height', height: Math.ceil(data.height * (page.look.scale || 1)) });
  } else if (content.kind === 'artifact' || content.kind === 'visual') {
    const places = pageScrollReport(data, generation);
    if (places) {
      page.scroll = places;
      emit({ type: 'scroll', places });
    }
  } else if (content.kind === 'screen') {
    const call = screenCall(data, generation);
    if (!call) {
      // An otherwise valid save can carry a cycle or BigInt across
      // structured clone. The public storage format is JSON. Reject
      // this promise without replying to an untrusted frame or key.
      if (data?.method === 'save') {
        const valid = screenCall({ ...data, value: null }, generation);
        if (valid?.method === 'save') {
          child.contentWindow?.postMessage(
            screenReply(generation, valid.id, { error: 'This value cannot be saved as JSON.' }),
            '*',
          );
        }
      }
      return;
    }
    const owner = child;
    const current = generation;
    const { id, ...body } = call;
    const finish = (result: { value: unknown } | { error: string }) => {
      if (current === generation && owner === child)
        owner.contentWindow?.postMessage(screenReply(current, id, result), '*');
    };
    // Keep nested screen data out of the recursive host request envelope.
    // screenCall above already validated the frame, operation and value.
    const request =
      body.method === 'save'
        ? { method: 'saveEncoded', key: body.key, value: JSON.stringify(body.value) }
        : body;
    respond(request).then(
      (value) => finish({ value }),
      (cause) => finish({ error: cause.message }),
    );
  }
}

function frameBox(frame: HTMLIFrameElement, scale = 1) {
  frame.style.width = String(100 / scale) + '%';
  frame.style.height = String(100 / scale) + '%';
  frame.style.transform = 'scale(' + scale + ')';
}

function startFrame(display: Presentation) {
  const content = display.content;
  if (content.kind === 'files' || content.kind === 'render') return;
  const frame = document.createElement('iframe');
  const current = (generation = nonce());
  child = frame;
  frame.title =
    content.kind === 'screen'
      ? content.title
      : content.kind === 'visual'
        ? 'Interactive visualization'
        : 'Artifact preview';
  frame.setAttribute('sandbox', 'allow-scripts');
  frame.referrerPolicy = 'no-referrer';
  frameBox(frame, content.kind === 'artifact' ? 1 : display.look.scale);
  frame.addEventListener(
    'load',
    () => {
      if (current !== generation || frame !== child) return;
      const scroll = { scroll: display.scroll, scrollToken: current };
      const payload =
        content.kind === 'screen'
          ? screenPreview(
              content.html,
              current,
              { id: content.id, title: content.title },
              display.look,
              content.values,
              content.shell,
            )
          : content.kind === 'visual'
            ? { ...visualizationPreview(content.source, display.look, current), ...scroll }
            : { type: 'studio-artifact', source: content.source, ...scroll };
      frame.contentWindow?.postMessage(payload, '*');
      ready();
    },
    { once: true },
  );
  frame.addEventListener('error', () => error(new Error('Could not start the sandbox.')), {
    once: true,
  });
  if (native) {
    frame.src = content.kind === 'artifact' ? './surface-page.html' : './surface-preview.html';
  } else {
    if (!sandbox) throw new Error('Could not open the sandbox.');
    frame.srcdoc = JSON.parse(sandbox);
  }
  document.body.replaceChildren(frame);
}

function load(asset: 'files' | 'model') {
  if (!native) {
    const loaded = asset === 'model' ? window.StudioModel : window.StudioFiles;
    return loaded ? Promise.resolve() : Promise.reject(new Error('Viewer unavailable.'));
  }
  return new Promise<void>((ok, fail) => {
    const script = document.createElement('script');
    script.src = './surface-' + asset + '.js';
    script.onload = () => ok();
    script.onerror = () => fail(new Error('Viewer unavailable.'));
    document.head.append(script);
  });
}

function appearance(look: Look) {
  document.documentElement.dataset.theme = look.theme;
  const style = document.getElementById('appearance')!;
  style.textContent = (look.colors ? ':root{' + look.colors + '}' : '') + (look.rules || '');
}

async function present(message: Presentation) {
  if (page) return;
  page = message;
  appearance(page.look);
  if (message.content.kind === 'render') {
    if (!native || !message.stream) throw new Error('Model rendering needs a local computer.');
    await load('model');
    const response = await fetch('./media/' + token + '/0', { credentials: 'omit' });
    if (!response.ok) throw new Error('Could not read the model.');
    const { renderer, views } = await window.StudioModel.renderViews(
      await response.arrayBuffer(),
      message.content.format,
    );
    emit({ type: 'rendered', renderer, views });
  } else if (message.content.kind === 'files') {
    await load('files');
    let model: Promise<void> | undefined;
    const api: API = {
      ask: respond,
      emit,
      loadModel: () =>
        (model ??= load('model').catch((e) => {
          model = undefined;
          throw e;
        })),
      stream: message.stream && native ? './media/' + token + '/' : undefined,
    };
    files = window.StudioFiles.create(
      api,
      message.content.group,
      message.content.selected,
      message.content.sequence,
      message.content.inline,
      message.lighting,
    );
    files.visible(visible);
    ready();
  } else startFrame(message);
}

function command(text: unknown) {
  if (!valid || typeof text !== 'string') return;
  const message: Message = JSON.parse(text);
  switch (message.type) {
    case 'display':
      void present(message).catch(error);
      break;
    case 'fileView':
      if (page?.content.kind === 'files') {
        page.content.inline = message.inline;
        page.content.sequence = message.sequence ?? undefined;
        files?.present(message.inline, page.content.sequence);
      }
      break;
    case 'light':
      if (page?.content.kind==='files') {
        page.lighting=message.mode;
        files?.light(message.mode);
      }
      break;
    case 'pause':
      files?.pause();
      break;
    case 'visibility':
      visible = message.visible;
      files?.visible(visible);
      break;
    case 'appearance':
      appearance(message.look);
      if (!page) return;
      page.look = message.look;
      if (child && page.content.kind === 'screen') {
        frameBox(child, message.look.scale);
        child.contentWindow?.postMessage(screenTheme(generation, message.look), '*');
      } else if (page.content.kind === 'visual') startFrame(page);
      break;
    case 'reply': {
      const call = pending.get(message.id);
      if (!call) return;
      pending.delete(message.id);
      if ('Err' in message.result) call.reject(new Error(message.result.Err));
      else call.accept(message.result.Ok);
      break;
    }
  }
}

if (valid) {
  if (!native) {
    const focus = () => emit({ type: 'focus', focused: document.hasFocus() });
    addEventListener('blur', focus);
    addEventListener('focus', focus);
  }
  addEventListener('message', (event) => {
    if (!native && event.source === parent) command(event.data);
    else receiveChild(event);
  });
  native?.addEventListener('message', (event) => command(event.data));
  addEventListener('pagehide', () => files?.destroy());
  addEventListener('keydown', (event) => {
    if (page?.content.kind === 'files' && page.content.inline) return;
    if (visible && event.key === 'Escape' && !event.defaultPrevented) emit({ type: 'close' });
  });
  emit({ type: 'hello' });
}
