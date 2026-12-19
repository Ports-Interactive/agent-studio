// Functional check for self-sustaining drawing. A static transcript with
// no visible caret or live activity must let the compositor stop scheduling updates.
// Use real compositor callbacks, independently of app QA instrumentation.
export function watchPaint() {
  if (window.top !== window) return;
  const frame = window.requestAnimationFrame.bind(window);
  const calls = { requested: 0, drawing: 0 };
  // Read passively from the separate Chromium diagnostic. Do not run a
  // ticker inside the sample or read back a canvas, which would itself paint.
  window.paintActivity = () => ({...calls});
  let current = false,
    queued = false;
  const backend = new Set();
  let watching = false;
  const hook = (api, name, source) => {
    if (!api || !api.prototype[name]) return;
    const original = api.prototype[name];
    api.prototype[name] = function (...args) {
      backend.add(source);
      calls.drawing++;
      if (watching) current = true;
      return Reflect.apply(original, this, args);
    };
  };
  hook(globalThis.GPUQueue, 'submit', 'WebGPU');
  hook(globalThis.WebGL2RenderingContext, 'drawArrays', 'WebGL');
  hook(globalThis.WebGL2RenderingContext, 'drawElements', 'WebGL');
  hook(globalThis.WebGL2RenderingContext, 'drawArraysInstanced', 'WebGL');
  hook(globalThis.WebGL2RenderingContext, 'drawElementsInstanced', 'WebGL');
  hook(globalThis.WebGL2RenderingContext, 'blitFramebuffer', 'WebGL');
  window.requestAnimationFrame = (fn) => {
    calls.requested++;
    if (watching) queued = true;
    return frame(fn);
  };
  window.waitForRest = () =>
    new Promise((resolve) => {
      let remaining = 24;
      watching = true;
      const flags = [];
      const tick = () => {
        const flag = (queued ? 1 : 0) + (current ? 2 : 0);
        flags.push(flag);
        queued = current = false;
        if (--remaining) return frame(tick);
        watching = false;
        resolve({ backend: [...backend], flags: flags.join('') });
      };
      frame(tick);
    });
}
