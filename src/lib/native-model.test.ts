// The page the native window shows a 3D model on (native/web/src/model.ts): where it leaves a model as
// it goes out of sight, and where it opens one again, whose page another took meanwhile.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { Model, ToApp } from '../../native/web/src/app';
import type { CameraView, SceneState } from './model-scene';

const viewer = vi.hoisted(() => ({
  state: undefined as SceneState | undefined,
  taken: [] as unknown[],
}));
vi.mock('$lib/model-viewer', () => ({
  createModelViewer: () => ({
    setView: (view: CameraView, time?: number) => viewer.taken.push([view, time]),
    state: () => viewer.state,
    destroy() {},
  }),
}));

const camera: CameraView = { position: [1, 2, 3], target: [0, 0, 0] };
const model: Model = {
  kind: 'model',
  name: 'A model',
  format: 'glb',
  url: 'http://studio-file.localhost/run/0/tool',
  lighting: 'studio',
  chat: true,
};

beforeEach(() => {
  viewer.state = undefined;
  viewer.taken = [];
  const element = { addEventListener() {}, contains: () => false };
  vi.stubGlobal('document', { createElement: () => element, hasFocus: () => false });
  vi.stubGlobal('window', { addEventListener() {} });
  vi.stubGlobal('matchMedia', () => ({ matches: false }));
});
afterEach(() => vi.unstubAllGlobals());

async function open(model: Model) {
  const { modelPage } = await import('../../native/web/src/model');
  const said: ToApp[] = [];
  const page = modelPage(model, (message) => said.push(message));
  return { page, left: () => said.filter((message) => message.type === 'left') };
}

test('a model that goes out of sight tells where its camera and its animation are', async () => {
  const { page, left } = await open(model);
  // Nothing was drawn yet, so it opens again as it would for the first time.
  page.hear?.({ type: 'leaves' });
  expect(left()).toEqual([]);
  viewer.state = { ...camera, time: 2.5 };
  page.hear?.({ type: 'leaves' });
  expect(left()).toEqual([{ type: 'left', camera, time: 2.5 }]);
});

test('a model that closes leaves nothing behind that listens', async () => {
  const heard = new Map<string, unknown>();
  const target = (name: string) => ({
    addEventListener: (type: string, hear: unknown) => heard.set(`${name} ${type}`, hear),
    // As in a browser: only the very function that listens goes.
    removeEventListener(type: string, hear: unknown) {
      if (heard.get(`${name} ${type}`) === hear) heard.delete(`${name} ${type}`);
    },
  });
  vi.stubGlobal('window', target('window'));
  const element = { ...target('model'), contains: () => false };
  vi.stubGlobal('document', { createElement: () => element, hasFocus: () => false });
  const { page } = await open(model);
  expect([...heard.keys()]).toEqual(expect.arrayContaining(['window blur', 'model focusin']));
  page.close();
  expect([...heard.keys()]).toEqual([]);
});

test('a pinch on a Mac zooms as the fingers do', async () => {
  type Turn = { deltaY: number; ctrlKey: boolean; clientX: number };
  class WheelEvent extends Event {
    constructor(
      type: string,
      readonly turn: Turn,
    ) {
      super(type);
    }
  }
  vi.stubGlobal('WheelEvent', WheelEvent);
  const { pinches } = await import('../../native/web/src/model');
  const pinch = pinches();
  const canvas = new EventTarget();
  const turns: Turn[] = [];
  canvas.addEventListener('wheel', (event) => turns.push((event as WheelEvent).turn));
  for (const event of ['gesturestart', 'gesturechange']) canvas.addEventListener(event, pinch);
  const fingers = (type: string, scale: number) =>
    canvas.dispatchEvent(Object.assign(new Event(type), { scale, clientX: 40, clientY: 30 }));
  // How much closer the view goes with turns of the wheel and Ctrl (model-scene.ts).
  const closer = () => turns.reduce((all, { deltaY }) => all * Math.exp(-deltaY * 0.01), 1);
  fingers('gesturestart', 1);
  expect(turns).toEqual([]);
  fingers('gesturechange', 1.5);
  fingers('gesturechange', 2);
  expect(closer()).toBeCloseTo(2);
  expect(turns.every(({ ctrlKey, clientX }) => ctrlKey && clientX === 40)).toBe(true);
  // The next one begins anew.
  turns.length = 0;
  fingers('gesturestart', 1);
  fingers('gesturechange', 0.5);
  expect(closer()).toBeCloseTo(0.5);
});

test('a model opens again where it was left', async () => {
  await open({ ...model, camera, time: 2.5 });
  await open({ ...model, camera });
  await open(model);
  expect(viewer.taken).toEqual([
    [camera, 2.5],
    [camera, undefined],
  ]);
});
