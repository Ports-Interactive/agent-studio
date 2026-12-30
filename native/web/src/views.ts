// Pictures of a 3D model from around it, for a device that could not read the model itself: drawn as
// 1.x's window draws them (hostModelViews in src/lib/transport.ts), in a page nobody sees.
import { renderModelViews } from '$lib/model-scene';
import type { Page, Tell, Views } from './app';
import { address } from './system';

export function viewsPage({ format, url, count, side }: Views, tell: Tell): Page {
  let wanted = true;
  const draw = async () => {
    const answer = await fetch(address(url));
    if (!answer.ok) throw new Error((await answer.text()) || 'The model could not be read.');
    const bytes = await answer.arrayBuffer();
    return renderModelViews(bytes, format, { count, width: side, height: side });
  };
  draw().then(
    (views) => wanted && tell({ type: 'views', views }),
    (cause) => wanted && tell({ type: 'views', error: String(cause?.message ?? cause) }),
  );
  return {
    element: document.createElement('div'),
    close() {
      wanted = false;
    },
  };
}
