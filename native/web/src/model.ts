// A 3D model on the stage of 1.x (src/lib/model-viewer.ts): the app holds its controls.
import { createModelViewer } from '$lib/model-viewer';
import { WHEEL_SCOPE, engaged } from '$lib/wheel-focus';
import type { Model, Page, Tell } from './app';

export function modelPage(model: Model, tell: Tell): Page {
  const element = document.createElement('div');
  element.className = 'model-stage';
  element.setAttribute(WHEEL_SCOPE, '');
  element.tabIndex = -1;
  let { lighting } = model;
  let clip = 0;
  let playing = !matchMedia('(prefers-reduced-motion: reduce)').matches;
  let bytes: Promise<ArrayBuffer> | undefined;
  const read = async () => {
    const answer = await fetch(model.url);
    if (!answer.ok) throw new Error((await answer.text()) || 'The model could not be read.');
    return answer.arrayBuffer();
  };
  const viewer = createModelViewer(element, {
    label: model.name,
    load: async () => ({
      format: model.format,
      // Read once, and again after a failure.
      bytes: await (bytes ??= read().catch((error) => {
        bytes = undefined;
        throw error;
      })),
    }),
    readAhead: true,
    chat: model.chat,
    clip: () => clip,
    playing: () => playing,
    lighting: () => lighting,
    onStatus(status) {
      tell({ type: 'model', ...status });
      if (status.phase !== 'loading') tell({ type: 'shown' });
    },
  });
  // In a chat the wheel zooms the model only while the reader works with it.
  const reach = () => {
    const keeps = !model.chat || engaged(element);
    tell({ type: 'wheel', up: false, down: false, left: false, right: false, keeps });
  };
  const events = ['focusin', 'focusout', 'pointerenter'];
  for (const event of events) element.addEventListener(event, () => queueMicrotask(reach));
  return {
    element,
    hear(message) {
      if (message.type === 'zoom') viewer.zoom(message.factor);
      else if (message.type === 'reset') viewer.reset();
      else if (message.type === 'retry') viewer.retry();
      else if (message.type === 'clip') viewer.setClip((clip = message.clip));
      else if (message.type === 'playing') viewer.setPlaying((playing = message.playing));
      else if (message.type === 'lighting') viewer.setLighting((lighting = message.lighting));
    },
    close: () => viewer.destroy(),
  };
}
