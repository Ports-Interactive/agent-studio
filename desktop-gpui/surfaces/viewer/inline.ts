// A nested frame cannot bubble a scroll to GPUI. Offer vertical motion back to
// the conversation when the card isn't engaged or a finger is reading past it.
import { engaged, takesWheel, WHEEL_SCOPE } from '../../../src/lib/wheel-focus';
import type { API } from './controls';

type Drag = {
  id: number;
  target: Element;
  x: number;
  start: number;
  y: number;
  vertical?: boolean;
};

export function participate(root: HTMLElement, api: API, inline: () => boolean, signal: AbortSignal) {
  const options = { signal, capture: true, passive: false };
  // The frame moves with the conversation. Its client coordinates would
  // count that same motion again on the next touch event.
  const fingerY = (e: PointerEvent) => e.isTrusted ? e.screenY : e.clientY;
  const scroll = (pixels: number, wheel = false) => {
    if (pixels && Number.isFinite(pixels)) api.emit({ type: 'readPast', pixels, wheel });
  };
  root.setAttribute(WHEEL_SCOPE, '');
  root.addEventListener('wheel', (e) => {
    if (!inline() || !e.cancelable) return;
    if (e.target instanceof Element && e.target.closest('.picker-list')) return;
    if (e.target instanceof Element &&
      e.target.closest('.surface-model,.surface-image') &&
      takesWheel(e, document.hasFocus() && engaged(root))) return;
    if (Math.abs(e.deltaX) >= Math.abs(e.deltaY) || e.shiftKey) return;
    const line = e.deltaMode === WheelEvent.DOM_DELTA_LINE;
    scroll(e.deltaY * (line ? 21 : e.deltaMode === WheelEvent.DOM_DELTA_PAGE ? innerHeight : 1), line);
    e.stopImmediatePropagation();
    e.preventDefault();
  }, options);
  let drag: Drag | undefined;
  const touches = new Set<number>();
  root.addEventListener('pointerdown', e => {
    if (!inline() || e.pointerType !== 'touch') return;
    touches.add(e.pointerId);
    if (touches.size > 1) { drag = undefined; return; }
    const target = e.target;
    if (!(target instanceof Element) || target.closest('button,input,video,.surface-image.zoomed')) return;
    drag = { id:e.pointerId,target,x:e.clientX,y:fingerY(e),start:fingerY(e) };
  }, options);
  root.addEventListener('pointermove', e => {
    if (!inline() || drag?.id !== e.pointerId) return;
    if (drag.vertical === undefined) {
      const dx = Math.abs(e.clientX-drag.x);
      const dy = Math.abs(fingerY(e)-drag.start);
      if (Math.max(dx,dy) < 5) { e.stopImmediatePropagation(); return; }
      drag.vertical = dy > dx;
      if (drag.vertical) {
        // Hand the gesture off once. The image or OrbitControls must not see a
        // matching release as a click, or retain a captured pointer.
        const state=drag;
        state.target.dispatchEvent(new PointerEvent('pointercancel',{
          pointerId:e.pointerId,pointerType:'touch',bubbles:true,
        }));
        drag=state;
        touches.add(e.pointerId);
        if (root.hasPointerCapture(e.pointerId) || e.isTrusted) root.setPointerCapture(e.pointerId);
      }
    }
    if (!drag.vertical) return;
    const y = fingerY(e);
    scroll(drag.y-y);
    drag.y=y;
    e.stopImmediatePropagation();
    e.preventDefault();
  },options);
  const stop = (e: PointerEvent) => {
    touches.delete(e.pointerId);
    if (drag?.id !== e.pointerId) return;
    if (drag.vertical && e.type==='pointerup') e.stopImmediatePropagation();
    drag=undefined;
  };
  root.addEventListener('pointerup',stop,options);
  root.addEventListener('pointercancel',stop,options);
}
