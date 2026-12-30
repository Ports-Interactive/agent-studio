// Visuals, artifacts and screens in the sandboxed frame of 1.x: the same attributes, bootstrap page
// (src/lib/artifact-preview.html) and documents as VisualizationView.svelte, ArtifactViewer.svelte
// and ScreenView.svelte give it.
import { frameBox, frameKey, frameLook, type FrameKind } from '$lib/frame-look';
import { pageScrollReport } from '$lib/page-scroll';
import { screenPreview } from '$lib/screen-preview';
import { screenCall, screenReply, screenTheme } from '$lib/screens';
import { textSizes } from '$lib/appearance-settings';
import { usesKit } from '$lib/kit';
import { visualizationPreview } from '$lib/visualization-preview';
import { visualizationThemes } from '$lib/visualizations';
import type { Artifact, Page, Reach, Screen, Shown, Tell, Visual } from './app';
import { address } from './system';

const origin = address('http://studio-artifact.localhost/');

/** How long a frame that says nothing of what it draws waits to be shown, in milliseconds. */
const SILENT = 1000;

/** A frame that gets what `message` answers once its bootstrap page has loaded. */
function sandbox(
  name: string,
  path: '' | 'page',
  message: () => Promise<object>,
  heard: (data: unknown) => void,
  tell: Tell,
) {
  const frame = document.createElement('iframe');
  frame.title = name;
  frame.setAttribute('sandbox', 'allow-scripts');
  frame.referrerPolicy = 'no-referrer';
  frame.allow =
    "camera 'none'; microphone 'none'; geolocation 'none'; clipboard-read 'none'; clipboard-write 'none'";
  let sent = false;
  frame.addEventListener('load', async () => {
    if (sent) return;
    sent = true;
    frame.contentWindow?.postMessage(await message(), '*');
    setTimeout(shown, SILENT);
  });
  let told = false;
  const shown = () => {
    if (told) return;
    told = true;
    tell({ type: 'shown' });
  };
  // Untrusted presentation telemetry: it can only place its own frame and scroll what holds it.
  const hear = ({ source, data }: MessageEvent) => {
    if (source !== frame.contentWindow || typeof data !== 'object' || !data) return;
    if (data.type === 'studio-drawn') shown();
    else if (data.type === 'studio-escape') tell({ type: 'escape' });
    else if (data.type === 'studio-wheel') {
      const { up, down, left, right, keeps } = data as Reach;
      tell({ type: 'wheel', up: !!up, down: !!down, left: !!left, right: !!right, keeps: !!keeps });
    } else if (data.type === 'studio-wheel-left') {
      const { x, y } = data;
      if (Number.isFinite(x) && Number.isFinite(y)) tell({ type: 'wheelLeft', x, y });
    } else heard(data);
  };
  addEventListener('message', hear);
  frame.src = origin + path;
  return { frame, close: () => removeEventListener('message', hear) };
}

/** Holds a frame that shows its page `scale` times as large as it was written. */
function box(frame: HTMLIFrameElement, scale: number, fill: boolean, own = '') {
  frame.style.cssText = frameBox(scale, fill) + own;
}
const scaleOf = ({ settings }: Shown, role: 'chat' | 'interface') =>
  settings.sizes[role] / textSizes[role].usual;

/**
 * A visual is as high as its content, which it reports. One made with the kit takes on another look as
 * it stands; any other is made anew, as in 1.x, since only its script knows what it drew with.
 */
export function visualFrame(content: Visual, shown: Shown, tell: Tell): Page {
  const element = document.createElement('div');
  element.className = 'visual';
  let key = '';
  let made: ReturnType<typeof sandbox> | undefined;
  let current = shown;
  let height = content.height ? content.height / scaleOf(shown, 'chat') : 96;
  const size = () => {
    if (made) box(made.frame, scaleOf(current, 'chat'), false, `;height:${height}px`);
  };
  const report = () => tell({ type: 'height', height: height * scaleOf(current, 'chat') });
  const make = (now: Shown) => {
    made?.close();
    const token = crypto.randomUUID();
    made = sandbox(
      'Visualization',
      '',
      async () => {
        const look = await frameLook(now, 'visual', content.source);
        // The look changed while its fonts were read, when no page was there to hear of it.
        if (now !== current) queueMicrotask(follow);
        return visualizationPreview(content.source, look, token);
      },
      (data) => {
        const said = data as { type?: unknown; token?: unknown; height?: unknown };
        if (said.type !== 'studio-visualization-size' || said.token !== token) return;
        if (typeof said.height !== 'number' || !(said.height >= 0)) return;
        height = Math.max(24, Math.ceil(said.height));
        size();
        report();
      },
      tell,
    );
    element.replaceChildren(made.frame);
  };
  /** Tells the visual of another look (kit.js): its colors, and what comes after its own defaults. */
  let styling = 0;
  const follow = async () => {
    const mine = ++styling;
    const { theme, colors, rules = '' } = await frameLook(current, 'visual', content.source);
    if (mine !== styling) return;
    const look = `:root{${colors ?? visualizationThemes[theme]}}${rules}`;
    made?.frame.contentWindow?.postMessage({ type: 'studio-look', theme, look }, '*');
  };
  const show = () => {
    const next = frameKey(current, 'visual', content.source);
    if (next !== key) {
      if (made && usesKit(content.source)) void follow();
      else make(current);
    }
    key = next;
    size();
  };
  show();
  return {
    element,
    restyle(now) {
      const [before, after] = [current, now].map((shown) => scaleOf(shown, 'chat'));
      current = now;
      show();
      if (before !== after) report();
    },
    close: () => made?.close(),
  };
}

/** An artifact's page fills its view, and opens where the reader left it. */
export function artifactFrame(content: Artifact, shown: Shown, tell: Tell): Page {
  const token = crypto.randomUUID();
  const scroll = { scrollToken: token, scroll: content.scroll };
  const { frame, close } = sandbox(
    'Artifact',
    content.visual ? '' : 'page',
    async () => ({
      ...(content.visual
        ? visualizationPreview(content.source, await frameLook(shown, 'visual', content.source))
        : { type: 'studio-artifact', source: content.source }),
      ...scroll,
    }),
    (data) => {
      const places = pageScrollReport(data, token);
      if (places) tell({ type: 'scrolled', places });
    },
    tell,
  );
  const element = document.createElement('div');
  element.className = content.visual ? 'artifact visualization-preview' : 'artifact';
  element.append(frame);
  const size = (now: Shown) => box(frame, content.visual ? scaleOf(now, 'chat') : 1, true);
  size(shown);
  return { element, restyle: size, close };
}

/** A screen fills its view, and its bridge goes on to the app (native/src/web/page.rs). */
export function screenFrame(content: Screen, shown: Shown, tell: Tell): Page {
  const token = crypto.randomUUID();
  let now = shown;
  let styling = 0;
  const kind: FrameKind = 'screen';
  const restyle = async () => {
    const mine = ++styling;
    const look = await frameLook(now, kind, content.source);
    if (mine === styling) frame.contentWindow?.postMessage(screenTheme(token, look), '*');
  };
  const { frame, close } = sandbox(
    content.screen.title,
    '',
    async () => {
      const mine = ++styling;
      const look = await frameLook(now, kind, content.source);
      // The look changed while its fonts were read, when no page was there to hear of it.
      if (mine !== styling) queueMicrotask(restyle);
      return screenPreview(
        content.source,
        token,
        content.screen,
        look,
        content.values,
        content.shell,
      );
    },
    (data) => {
      const call = screenCall(data, token);
      if (call) tell({ type: 'screen', call: { ...call, id: `${call.id}@${token}` } });
    },
    tell,
  );
  const element = document.createElement('div');
  element.className = 'screen';
  element.append(frame);
  const size = () => box(frame, scaleOf(now, 'interface'), true);
  size();
  return {
    element,
    restyle(next) {
      const changed = frameKey(now, kind, content.source) !== frameKey(next, kind, content.source);
      now = next;
      size();
      if (changed) void restyle();
    },
    hear(message) {
      if (message.type !== 'answer') return;
      // One loaded again in the same view counts its calls anew: an answer to the page before it is
      // none of its own.
      const [id, of] = message.id.split('@');
      if (of !== token) return;
      const result = message.ok
        ? { value: message.value ?? null }
        : { error: message.error ?? 'The call failed.' };
      frame.contentWindow?.postMessage(screenReply(token, Number(id), result), '*');
    },
    close,
  };
}
