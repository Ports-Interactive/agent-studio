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
    if (element) add(key, element);
  }
  return places;
}

/** Stops everything that moves where it is `after` milliseconds into it, or at its end. */
function still(after: number | null) {
  for (const animation of document.getAnimations()) {
    const timing = animation.effect?.getComputedTiming();
    const end = Number(timing?.endTime ?? 0);
    animation.pause();
    animation.currentTime = after ?? (Number.isFinite(end) ? end : 1000);
  }
}

/** Brings everything that moves and ends to its end. */
function finish() {
  for (const animation of document.getAnimations())
    if (Number.isFinite(Number(animation.effect?.getComputedTiming().endTime))) animation.finish();
}

Object.assign(window, { measure, still, finish });
document.body.dataset.ready = '1';
