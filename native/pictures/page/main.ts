// Mounts one scene of 1.x's own components and classes: `?scene=buttons`.
import '$lib/styles.css';
import { initAppearance } from '$lib/appearance.svelte';
import { mount, type Component } from 'svelte';

const scenes = import.meta.glob<{
  default: Component;
  measures?: Record<string, string>;
  /** Comes once what the scene loads shows. */
  ready?: () => Promise<void>;
}>('./scenes/*.svelte');
const name = new URLSearchParams(location.search).get('scene') ?? '';
const scene = await scenes[`./scenes/${name}.svelte`]?.();
if (!scene) throw new Error(`there is no scene ${name}`);
initAppearance();
mount(scene.default, { target: document.body });
await document.fonts.ready;
await scene.ready?.();

/** Whether a box that scrolls it has it out of sight, where a long list of the window's makes nothing. */
function isScrolledAway(element: Element) {
  const { top, bottom } = element.getBoundingClientRect();
  for (let box = element.parentElement; box; box = box.parentElement) {
    if (!/auto|scroll/.test(getComputedStyle(box).overflowY)) continue;
    const view = box.getBoundingClientRect();
    if (bottom <= view.top || top >= view.bottom) return true;
  }
  return false;
}

/** Where what the scene names is: elements with `data-measure`, and the scene's own selectors. */
function measure() {
  const places: Record<string, number[]> = {};
  const add = (key: string, element: Element) => {
    const { x, y, width, height } = element.getBoundingClientRect();
    // Where it is laid out: a pressed button only looks smaller.
    const scale = Number.parseFloat(getComputedStyle(element).scale) || 1;
    const [across, down] = [width / scale, height / scale];
    places[key] = [x + (width - across) / 2, y + (height - down) / 2, across, down];
  };
  for (const element of document.querySelectorAll<HTMLElement>('[data-measure]'))
    add(element.dataset.measure!, element);
  for (const [key, selector] of Object.entries(scene.measures ?? {})) {
    const element = document.querySelector(selector);
    if (element && !isScrolledAway(element)) add(key, element);
  }
  return places;
}

/** Stops everything that moves where it is `after` milliseconds into it, or at its end. What moves for
 * as long as something lasts stands as it does without motion then. */
function still(after: number | null) {
  // In the app a dialog over the page lies on a layer of its own, which draws its text in gray.
  for (const dialog of document.querySelectorAll<HTMLElement>('dialog:modal'))
    dialog.style.willChange = 'opacity';
  if (after === null) finish();
  for (const animation of document.getAnimations()) {
    if (after === null) {
      animation.cancel();
      continue;
    }
    animation.pause();
    animation.currentTime = after;
  }
}

/** Brings everything that moves and ends to its end, and answers how many did. */
function finish() {
  const moving = document
    .getAnimations()
    .filter((one) => Number.isFinite(Number(one.effect?.getComputedTiming().endTime)));
  for (const animation of moving) animation.finish();
  return moving.length;
}

Object.assign(window, { measure, still, finish });
document.body.dataset.ready = '1';
