// Keep three.js, its loaders, lighting and animation code out of startup.
export { createModelViewer } from '../../../src/lib/model-viewer';
import { renderModelViews, type ModelFormat } from '../../../src/lib/model-scene';
import { modelViewCount, modelViewsRenderer } from '../../../src/lib/tool-output';

export async function renderViews(data: ArrayBuffer, format: ModelFormat) {
  const views = await renderModelViews(data, format, {
    count: modelViewCount,
    width: 1600,
    height: 1600,
  });
  return { renderer: modelViewsRenderer, views };
}
