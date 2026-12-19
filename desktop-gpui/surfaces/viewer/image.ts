import {
  imageZoom,
  wheelFactor,
  zoomLabel,
  type Point,
  type SharedView,
  type Size,
  type Stage,
} from '../../../src/lib/image-zoom';
import { toolOutputImageSchema, toolOutputImageUrl } from '../../../src/lib/tool-output';
import { button, element, icon, type Mount } from './controls';

export async function picture(mount: Mount) {
  const { stage, api, slot, signal, sync, comparison } = mount;
  const image = element('img', 'picture');
  image.alt = mount.file.name;
  image.draggable = false;
  image.src = api.stream
    ? api.stream + slot
    : toolOutputImageUrl(toolOutputImageSchema.parse(await api.ask({ method: 'image', slot })));
  if (signal.aborted) return;
  await image.decode();
  if (signal.aborted) return;
  const size: Size = { width: image.naturalWidth, height: image.naturalHeight };
  const heading = comparison ? null : document.querySelector('header');
  const room = (): Stage => {
    const width = stage.clientWidth;
    const height = stage.clientHeight;
    if (comparison) return { width, height };
    const phone = width <= 640;
    const side = phone ? 8 : stage.closest('.stepping') ? 76 : 28;
    return {
      width,
      height,
      left: side,
      right: side,
      top: (heading?.clientHeight || 0) + (phone ? 4 : 8),
      bottom: phone ? 64 : 72,
    };
  };
  const key = String(slot);
  const zoom = imageZoom(comparison);
  let area = room();
  let view = zoom.fitView(size, area);
  const scale = element('output', 'scale');
  const smaller = icon('minus', 'Zoom out', () => adjust(0.8));
  const larger = icon('plus', 'Zoom in', () => adjust(1.25));
  const fit = icon('fit', 'Fit to window', () => reset());
  const actual = button('1:1', () => adjust(1 / view.scale));
  actual.setAttribute('aria-label','Actual size');
  actual.title = 'Actual size';
  if (!comparison) mount.controls.append(smaller, scale, larger, fit, actual);
  stage.classList.add('surface-image');
  stage.tabIndex = 0;
  stage.replaceChildren(image);
  const report = () => zoom.shareView(view, size, area);
  function draw(tell = true) {
    image.style.transform =
      'translate(' + view.x + 'px,' + view.y + 'px) scale(' + view.scale + ')';
    stage.classList.toggle('zoomed', zoom.isZoomed(view, size, area));
    scale.textContent = zoomLabel(view.scale);
    if (!comparison) {
      const limits = zoom.scaleLimits(size, area);
      smaller.disabled = view.scale <= limits.min * 1.001;
      larger.disabled = view.scale >= limits.max / 1.001;
      fit.disabled = Math.abs(view.scale / zoom.fitScale(size,area) - 1) < 1e-3;
      actual.disabled = Math.abs(view.scale - 1) < 1e-3;
    }
    if (tell) sync.moved(key, 'expanded', { kind: 'image', view: report() });
  }
  const take = (state: SharedView) => {
    view = zoom.takeView(state, size, area);
    draw(false);
  };
  const center = () => ({ x: area.width / 2, y: area.height / 2 });
  const adjust = (factor: number, anchor = center()) => {
    view = zoom.zoomAt(view, factor, anchor, size, area);
    draw();
  };
  const reset = () => {
    view = zoom.fitView(size, area);
    draw();
  };
  const toggle = (at: Point) => {
    view = zoom.toggleZoom(view, at, size, area);
    draw();
  };
  mount.register({
    view: () => ({ kind: 'image', view: report() }),
    follow: (_, other) => {
      if (other.kind === 'image') take(other.view);
    },
    zoom: (_, factor) => adjust(factor),
    reset,
  });
  const shared = sync.shared(key, 'expanded', 'image');
  if (shared?.kind === 'image') take(shared.view);
  else draw(false);
  // The scale label can move the toolbar and change the observed stage's
  // dimensions again. Coalesce the writes outside ResizeObserver delivery.
  let pending = 0;
  function resize() {
    pending = 0;
    if (signal.aborted) return;
    const next = room();
    if (!next.width || !next.height || (next.width === area.width && next.height === area.height && next.top === area.top))
      return;
    const prior = report();
    area = next;
    take(prior);
  }
  const sizes = new ResizeObserver(() => {
    if (!pending && !signal.aborted) pending = requestAnimationFrame(resize);
  });
  sizes.observe(stage);
  if (heading) sizes.observe(heading);
  signal.addEventListener(
    'abort',
    () => {
      sizes.disconnect();
      cancelAnimationFrame(pending);
    },
    { once: true },
  );

  const local = (event: MouseEvent) => {
    const bounds = stage.getBoundingClientRect();
    return { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
  };
  stage.onwheel = (event) => {
    if (!event.cancelable) return;
    event.preventDefault();
    adjust(wheelFactor(event, area.height), local(event));
  };
  stage.ondragstart = (event) => event.preventDefault();
  stage.ondblclick = (event) => {
    if (event instanceof PointerEvent && event.pointerType === 'touch') return;
    toggle(local(event));
  };
  stage.onkeydown = (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const delta = {
      ArrowLeft: [32, 0],
      ArrowRight: [-32, 0],
      ArrowUp: [0, 32],
      ArrowDown: [0, -32],
    }[event.key];
    if (delta && zoom.isZoomed(view, size, area)) {
      view = zoom.panBy(view, delta[0], delta[1], size, area);
      draw();
    } else if (event.key === '+' || event.key === '=') adjust(1.25);
    else if (event.key === '-') adjust(0.8);
    else if (event.key === '0' || event.key === 'Home') reset();
    else if (event.key === '1') adjust(1 / view.scale);
    else if (event.key === 'Enter' && mount.inline()) api.emit({type:'expand'});
    else if (event.key === 'Enter') toggle(center());
    else return;
    event.preventDefault();
  };

  const points = new Map<number, Point>();
  let first: Point | undefined;
  let touched: { at: Point; time: number } | undefined;
  let drag = false;
  const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);
  stage.onpointerdown = (event) => {
    if (event.button !== 0) return;
    stage.focus({ preventScroll: true });
    stage.setPointerCapture(event.pointerId);
    const at = local(event);
    if (points.size === 0) {
      first = at;
      drag = false;
    } else {
      first = undefined;
      touched = undefined;
    }
    points.set(event.pointerId, at);
  };
  stage.onpointermove = (event) => {
    const before = points.get(event.pointerId);
    if (!before) return;
    const after = local(event);
    if (first && distance(after, first) > 5) drag = true;
    const other = [...points].find(([id]) => id !== event.pointerId)?.[1];
    points.set(event.pointerId, after);
    if (other) {
      view = zoom.zoomAt(
        view,
        distance(after, other) / Math.max(1, distance(before, other)),
        { x: (before.x + other.x) / 2, y: (before.y + other.y) / 2 },
        size,
        area,
      );
    } else if (!drag || !zoom.isZoomed(view, size, area)) return;
    view = zoom.panBy(
      view,
      (after.x - before.x) / (other ? 2 : 1),
      (after.y - before.y) / (other ? 2 : 1),
      size,
      area,
    );
    draw();
  };
  stage.onpointerup = (event) => {
    if (!points.delete(event.pointerId) || points.size || !first) return;
    const end = local(event);
    if (drag) {
      if (!comparison && !zoom.isZoomed(view, size, area)) {
        const dx = end.x - first.x;
        if (Math.abs(dx) >= 48 && Math.abs(dx) > Math.abs(end.y - first.y))
          mount.select(dx < 0 ? 1 : -1);
      }
    } else if (comparison && mount.inline()) {
      api.emit({type:'expand'});
    } else if (!comparison && !zoom.onImage(view, first, size) && !zoom.onImage(view, end, size)) {
      api.emit({ type: 'close' });
    } else if (event.pointerType === 'touch') {
      const time = performance.now();
      if (touched && time - touched.time < 350 && distance(end, touched.at) < 28) {
        touched = undefined;
        toggle(end);
      } else touched = { at: end, time };
    }
    first = undefined;
  };
  stage.onlostpointercapture = stage.onpointercancel = (event) => {
    if (points.delete(event.pointerId)) first = undefined;
  };
}
