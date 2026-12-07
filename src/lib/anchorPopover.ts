// A top-layer popover escapes the horizontally scrolling settings toolbar and
// modal clipping, while remaining in the trigger's DOM/accessibility scope. It is as wide as
// its trigger and at least `width`, within the viewport, and begins where its trigger begins, or
// with `end` ends where it ends.
type Anchor = { trigger: HTMLElement; width?: number; end?: boolean };
export function anchorPopover(
  node: HTMLElement,
  { trigger, width: least = 288, end = false }: Anchor,
) {
  node.showPopover();
  const viewport = window.visualViewport;
  let frame = 0;
  function position() {
    frame = 0;
    const anchor = trigger.getBoundingClientRect();
    const left = viewport?.offsetLeft ?? 0;
    const top = viewport?.offsetTop ?? 0;
    const width = viewport?.width ?? window.innerWidth;
    const height = viewport?.height ?? window.innerHeight;
    const margin = 8;
    const gap = 6;
    const panelWidth = Math.min(Math.max(least, anchor.width), width - margin * 2);
    node.style.width = `${panelWidth}px`;
    const below = Math.max(0, top + height - margin - anchor.bottom - gap);
    const above = Math.max(0, anchor.top - gap - top - margin);
    // Its parts as they would be with room: the heading or field above, the whole list and any
    // controls below it.
    const naturalHeight = Math.min(
      400,
      [...node.children].reduce(
        (sum, part) => sum + Math.max(part.getBoundingClientRect().height, part.scrollHeight),
        14,
      ),
    );
    // Composer completions belong above the input, leaving its Send button and
    // usage row exposed even when a short list could fit below the textarea.
    const openAbove =
      (trigger instanceof HTMLTextAreaElement && above >= naturalHeight) ||
      (below < naturalHeight && above > below);
    node.style.maxHeight = `${openAbove ? above : below}px`;
    const panelHeight = node.getBoundingClientRect().height;
    const start = end ? anchor.right - panelWidth : anchor.left;
    node.style.left = `${Math.max(left + margin, Math.min(start, left + width - panelWidth - margin))}px`;
    node.style.top = `${openAbove ? anchor.top - gap - panelHeight : anchor.bottom + gap}px`;
  }
  function schedule() {
    if (!frame) frame = requestAnimationFrame(position);
  }
  position();
  const observer = new ResizeObserver(schedule);
  observer.observe(trigger);
  // Option/model catalogs can finish loading while a picker is open.
  for (const part of node.children) observer.observe(part);
  window.addEventListener('resize', schedule);
  document.addEventListener('scroll', schedule, true);
  viewport?.addEventListener('resize', schedule);
  viewport?.addEventListener('scroll', schedule);
  return {
    update(next: Anchor) {
      least = next.width ?? 288;
      end = next.end ?? false;
      schedule();
    },
    destroy() {
      cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener('resize', schedule);
      document.removeEventListener('scroll', schedule, true);
      viewport?.removeEventListener('resize', schedule);
      viewport?.removeEventListener('scroll', schedule);
    },
  };
}
