// A 3D model on the stage of 1.x (src/lib/model-viewer.ts): the app holds its controls.
import { createModelViewer } from '$lib/model-viewer';
import type { Model, Page, Tell } from './app';
import { address } from './system';

/** What WebKit says of a pinch: how far apart its fingers are, of as far as they began, and where the pointer is. */
type Pinch = Event & { scale: number; clientX: number; clientY: number };

/**
 * Turns the wheel with Ctrl held as two fingers pinch a touchpad, by which every other browser tells of that
 * (src/lib/wheel-focus.ts) and WebKit does not.
 */
export function pinches() {
  let last = 1;
  return (event: Event) => {
    const { type, target, scale, clientX, clientY } = event as Pinch;
    event.preventDefault();
    if (type === 'gesturechange') {
      // The view follows the fingers (src/lib/model-scene.ts).
      const deltaY = 100 * Math.log(last / scale);
      const turn = { deltaY, clientX, clientY, ctrlKey: true, bubbles: true, cancelable: true };
      target?.dispatchEvent(new WheelEvent('wheel', turn));
    }
    last = scale;
  };
}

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
    const answer = await fetch(address(model.url));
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
  // Each is taken away by hand: an older WebKit, which draws no model, knows no signal that does it.
  const listens: [EventTarget, string[], (event: Event) => void][] = [
    [element, ['focusin', 'focusout', 'pointerenter'], soon],
    [element, ['gesturestart', 'gesturechange'], pinches()],
    [window, ['focus', 'blur'], soon],
  ];
  for (const [of, events, hear] of listens)
    for (const event of events) of.addEventListener(event, hear);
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
      for (const [of, events, hear] of listens)
        for (const event of events) of.removeEventListener(event, hear);
      viewer.destroy();
    },
  };
}
