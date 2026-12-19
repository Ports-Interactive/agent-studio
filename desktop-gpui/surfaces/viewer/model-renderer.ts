// The Windows WebKit port can keep submitting frames to WebGL after a
// resize while presenting a transparent layer forever. The phone viewer
// often resizes immediately after learning the height of its controls.
// Keep the canvas that owns input and ARIA in place. On this port only,
// present the completed WebGL frame to it before the drawing buffer expires.
import { WebGLRenderer as ThreeRenderer, type WebGLRendererParameters } from 'three';
export * from 'three';

class PresentedRenderer extends ThreeRenderer {
  constructor(options: WebGLRendererParameters = {}) {
    const canvas = options.canvas;
    // The offscreen eight-view renderer reads the GL drawing buffer directly.
    const display =
      !options.preserveDrawingBuffer && canvas instanceof HTMLCanvasElement ? canvas : undefined;
    const painter = display?.getContext('2d');
    if (!display || !painter) {
      super(options);
      return;
    }

    const surface = document.createElement('canvas');
    super({ ...options, canvas: surface });
    const lost = () => display.dispatchEvent(new Event('webglcontextlost'));
    surface.addEventListener('webglcontextlost', lost);
    const dispose = this.dispose.bind(this);
    this.dispose = () => {
      surface.removeEventListener('webglcontextlost', lost);
      dispose();
    };

    const render = this.render.bind(this);
    this.render = (scene, camera) => {
      render(scene, camera);
      // Picking, shadow maps and lighting have their own render targets.
      if (this.getRenderTarget() || !surface.width || !surface.height) return;
      if (display.width !== surface.width) display.width = surface.width;
      if (display.height !== surface.height) display.height = surface.height;
      painter.globalCompositeOperation = 'copy';
      painter.drawImage(surface, 0, 0);
    };
  }
}

export const WebGLRenderer =
  navigator.platform.startsWith('Win') && navigator.vendor === 'Apple Computer, Inc.'
    ? PresentedRenderer
    : ThreeRenderer;
