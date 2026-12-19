import {
  modelBytes,
  modelFormats,
  modelViewsSchema,
  toolOutputImageUrl,
  toolOutputModelSchema,
  type ModelViews,
  type ToolOutputModelType,
} from '../../../src/lib/tool-output';
import type { ModelViewer, ViewerStatus } from '../../../src/lib/model-viewer';
import { button, element, failure, icon, type Mount } from './controls';

import { picker } from './picker';

function views(mount: Mount, data: ModelViews, reason: string) {
  const { stage, sync, slot, controls } = mount;
  const key = String(slot);
  const picture = element('img', 'turn');
  picture.alt = mount.file.name;
  picture.draggable = false;
  stage.tabIndex = 0;
  stage.title = reason;
  stage.replaceChildren(picture);
  let turn = 0;
  function apply(next: number, notify: boolean) {
    turn = ((next % data.views.length) + data.views.length) % data.views.length;
    picture.src = toolOutputImageUrl(data.views[turn]);
    if (notify) sync.moved(key, 'expanded', { kind: 'turn', turn });
  }
  const shared = sync.shared(key, 'expanded', 'turn');
  apply(shared?.kind === 'turn' ? shared.turn : 0, false);
  controls.append(
    icon('back', 'Turn left', () => apply(turn - 1, true)),
    icon('next', 'Turn right', () => apply(turn + 1, true)),
    button('Retry 3D', mount.retry),
  );
  mount.register({
    view: () => ({ kind: 'turn', turn }),
    follow: (_, view) => {
      if (view.kind === 'turn') apply(view.turn, false);
    },
    zoom() {},
    reset() {
      apply(0, true);
    },
  });
  let start: { x: number; turn: number } | undefined;
  stage.onpointerdown = (event) => {
    start = { x: event.clientX, turn };
    stage.setPointerCapture(event.pointerId);
  };
  stage.onpointermove = (event) => {
    if (!start) return;
    const next =
      start.turn + Math.round((event.clientX - start.x) / Math.max(stage.clientWidth / 6, 18));
    if (turn !== next) apply(next, true);
  };
  stage.onlostpointercapture =
    stage.onpointerup =
    stage.onpointercancel =
      () => {
        start = undefined;
      };
  stage.onkeydown = (event) => {
    if (!['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
    apply(turn + (event.key === 'ArrowRight' ? 1 : -1), true);
    event.preventDefault();
  };
}

export async function model(mount: Mount) {
  const { stage, slot, api, file, sync, signal } = mount;
  const key = String(slot);
  let clip = 0;
  let playing = !matchMedia('(prefers-reduced-motion: reduce)').matches;
  let viewer: ModelViewer | undefined;
  let fallingBack = false;
  let animated = false;
  let clipPicker:AbortController | undefined;
  signal.addEventListener('abort',()=>clipPicker?.abort(),{once:true});
  const loader = element('div', 'notice', 'Loading…');
  const canvas = element('div', 'model-canvas');
  const clips = element('div', 'clips');
  stage.replaceChildren(canvas, loader);
  stage.classList.add('surface-model');
  mount.controls.append(clips);
  await api.loadModel();
  if (signal.aborted) return;
  async function load() {
    if (api.stream) {
      const response = await fetch(api.stream + slot, { credentials: 'omit', signal });
      if (!response.ok) throw new Error('Could not read the model.');
      return {
        format: modelFormats[file.mediaType as ToolOutputModelType],
        bytes: await response.arrayBuffer(),
      };
    }
    const fileData = toolOutputModelSchema.parse(await api.ask({ method: 'model', slot }));
    return { format: fileData.format, bytes: await modelBytes(fileData) };
  }
  async function fallback(message: string) {
    if (fallingBack || signal.aborted) return;
    fallingBack = true;
    try {
      const data = modelViewsSchema.parse(await api.ask({ method: 'modelViews', slot }));
      if (signal.aborted) return;
      viewer?.destroy();
      viewer = undefined;
      clips.remove();
      views(mount, data, message);
    } catch {
      if (!signal.aborted) failure(mount, new Error(message || 'Could not show this model.'));
    }
  }
  const reflect = () =>
    mount.modelState({
      animated,
      playing,
      play(value) {
        playing = value;
        viewer?.setPlaying(value);
        reflect();
      },
      light(value) {
        viewer?.setLighting(value);
      },
    });
  function status(state: ViewerStatus) {
    if (signal.aborted) return;
    loader.hidden = state.phase === 'ready';
    if (state.phase === 'failed') {
      if (api.stream) failure(mount, new Error(state.message));
      else void fallback(state.message);
      return;
    }
    if (state.phase !== 'ready') return;
    animated = state.clips.length > 0;
    reflect();
    clips.replaceChildren();
    if (state.clips.length > 1) {
      clipPicker?.abort();
      clipPicker=new AbortController();
      picker(clips, 'Animation', state.clips, clip, (value) => {
        clip = value;
        viewer?.setClip(value);
      },clipPicker.signal);
    }
    const shared = sync.shared(key, 'expanded', 'model');
    if (shared?.kind === 'model') viewer?.setView(shared.view);
  }
  viewer = window.StudioModel.createModelViewer(canvas, {
    label: file.name,
    load,
    readAhead: false,
    chat: false,
    clip: () => clip,
    playing: () => playing,
    lighting: mount.lighting,
    onStatus: status,
    onView: (view) => sync.moved(key, 'expanded', { kind: 'model', view }),
  });
  mount.register({
    view: () => {
      const view = viewer?.view();
      return view && { kind: 'model', view };
    },
    follow(_, other) {
      if (other.kind === 'model') viewer?.setView(other.view);
    },
    zoom: (_, factor) => viewer?.zoom(factor),
    reset: () => viewer?.reset(),
  });
  mount.onVisibility((show) => viewer?.suspend(!show));
  signal.addEventListener('abort', () => viewer?.destroy(), { once: true });
}
