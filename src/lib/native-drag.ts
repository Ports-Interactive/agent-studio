/**
 * Keeps a press on a view the reader moves by dragging, a picture or a 3D model, for that view: its
 * `dragstart` handler, or that of the stage around it. With text selected across the view, the
 * browser would drag that text instead, and WebKit never reports such a press's release, so the
 * view went on following the pointer.
 */
export function preventNativeDrag(event: DragEvent) {
  event.preventDefault();
}
