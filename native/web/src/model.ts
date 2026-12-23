// A 3D model on the stage of 1.x (src/lib/model-viewer.ts): the app holds its controls.
import { createModelViewer } from '$lib/model-viewer';
import type { Model, Page, Tell } from './app';

export function modelPage(model: Model, tell: Tell): Page {
  const element = document.createElement('div');
  element.className = 'model-stage';
  element.tabIndex = -1;
  let { lighting } = model;
  let clip = model.clip ?? 0;
  let playing = model.playing ?? !matchMedia('(prefers-reduced-motion: reduce)').matches;
  let engaged = !model.chat;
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
    // The window sends it only the turns of the wheel that are its own (`reach`).
    chat: false,
    clip: () => clip,
    playing: () => playing,
    lighting: () => lighting,
    onStatus(status) {
      tell({ type: 'model', ...status });
      if (status.phase !== 'loading') tell({ type: 'shown' });
    },
    onView: (camera) => tell({ type: 'camera', camera }),
  });
  if (model.camera) viewer.setView(model.camera, model.time);
  // In a chat the wheel zooms the model only while the reader works with it: from a press on it, or
  // on its card, which the app tells of, until one elsewhere.
  const reach = () => {
    const held = document.hasFocus() && element.contains(document.activeElement);
    tell({
      type: 'wheel',
      up: false,
      down: false,
      left: false,
      right: false,
      keeps: engaged || held,
    });
  };
  const soon = () => queueMicrotask(reach);
  const listens = new AbortController();
  const { signal } = listens;
  for (const event of ['focusin', 'focusout', 'pointerenter'])
    element.addEventListener(event, soon, { signal });
  for (const event of ['focus', 'blur']) window.addEventListener(event, soon, { signal });
  reach();
  return {
    element,
    hear(message) {
      if (message.type === 'zoom') viewer.zoom(message.factor);
      else if (message.type === 'reset') viewer.reset();
      else if (message.type === 'retry') viewer.retry();
      else if (message.type === 'clip') viewer.setClip((clip = message.clip));
      else if (message.type === 'playing') viewer.setPlaying((playing = message.playing));
      else if (message.type === 'lighting') viewer.setLighting((lighting = message.lighting));
      else if (message.type === 'camera') viewer.setView(message.camera);
      else if (message.type === 'leaves') {
        const state = viewer.state();
        if (state) {
          const { time, ...camera } = state;
          tell({ type: 'left', camera, time });
        }
      } else if (message.type === 'engaged') {
        engaged = message.engaged;
        reach();
      }
    },
    close() {
      listens.abort();
      viewer.destroy();
    },
  };
}
