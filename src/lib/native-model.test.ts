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

test('a model opens again where it was left', async () => {
  await open({ ...model, camera, time: 2.5 });
  await open({ ...model, camera });
  await open(model);
  expect(viewer.taken).toEqual([
    [camera, 2.5],
    [camera, undefined],
  ]);
});
