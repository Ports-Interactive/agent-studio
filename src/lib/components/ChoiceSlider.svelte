<script module lang="ts">
  import { appearance } from '$lib/appearance.svelte';

  // The thumb's width: a stop lies where the thumb's center rests on it.
  const thumb = 20;
  // How far the first and last names reach past the middle of their stops, 36px from the popover's
  // edge.
  const reach = 34;
  // Each stop gets room for its name, and the slider adds the popover's padding and border, its
  // own side padding and the thumb.
  const spacing = 48;
  const frame = 54 + thumb;
  /** How wide a popover gives `count` stops room for their names. */
  export const sliderWidth = (count: number) =>
    Math.max(288, frame + Math.max(0, count - 1) * spacing * appearance.textScale);
</script>

<script lang="ts">
  import { keepFocus } from '$lib/keep-focus';

  type Option = {
    id: string;
    name: string;
    title?: string;
    /** It lies past the scale's end, as a mode of its own does, so a drag that overshoots stays at
     * the option before it: one has to rest on it for a moment. A press or an arrow key chooses it
     * as any other. */
    apart?: boolean;
  };

  let {
    options,
    value,
    label,
    onchange,
    onclose,
    onblur,
  }: {
    /** The choices in order, one stop each. */
    options: Option[];
    value: string;
    label: string;
    onchange: (value: string) => void;
    /** Escape or Enter asks to close the slider. */
    onclose?: () => void;
    onblur?: (event: FocusEvent) => void;
  } = $props();
  let input = $state<HTMLInputElement>();
  let track = $state<HTMLElement>();
  let names = $state<HTMLElement>();
  let room = $state(0);
  // Names that would touch, as larger text or a wider font makes them, take turns on more lines.
  let lines = $state(1);
  // While a pointer drags the thumb, it follows the pointer between stops.
  let dragging = $state(false);
  let dragAt = $state(0);
  let pointer: number | undefined;
  let pressedAt = 0;
  // The option apart a drag rests on, until it has for long enough.
  const REST_MS = 500;
  let nearing = $state<number>();
  let resting: ReturnType<typeof setTimeout> | undefined;
  const index = $derived(
    Math.max(
      0,
      options.findIndex((option) => option.id === value),
    ),
  );
  const stops = $derived(Math.max(1, options.length - 1));
  const progress = $derived(dragging ? dragAt : options.length > 1 ? index / stops : 0);

  export function focus() {
    input?.focus({ preventScroll: true });
  }

  function choose(at: number) {
    const option = options[at];
    if (option && option.id !== value) onchange(option.id);
  }
  // The last option of the scale itself.
  const last = $derived(options.findLastIndex((option) => !option.apart));
  function near(at?: number) {
    if (at === nearing) return;
    clearTimeout(resting);
    nearing = at;
    if (at == null) return;
    resting = setTimeout(() => {
      near();
      choose(at);
    }, REST_MS);
  }
  $effect(() => () => clearTimeout(resting));
  // Where along the stops a point lies, from 0 at the first to 1 at the last.
  function along(x: number) {
    if (!track) return 0;
    const box = track.getBoundingClientRect();
    const travel = box.width - thumb;
    return travel > 0 ? Math.min(1, Math.max(0, (x - box.left - thumb / 2) / travel)) : 0;
  }

  function press(event: PointerEvent) {
    if (event.button !== 0 || options.length < 2) return;
    // Focus stays on the slider (`keepFocus` below), whose keys go on working.
    focus();
    pointer = event.pointerId;
    pressedAt = event.clientX;
    try {
      (event.currentTarget as Element).setPointerCapture(event.pointerId);
    } catch {
      // A pointer the browser no longer tracks still chooses where it pressed.
    }
    const name = (event.target as Element).closest<HTMLElement>('[data-stop]');
    choose(name ? Number(name.dataset.stop) : Math.round(along(event.clientX) * stops));
  }
  function move(event: PointerEvent) {
    if (event.pointerId !== pointer) return;
    if (!dragging && Math.abs(event.clientX - pressedAt) < 3) return;
    dragging = true;
    dragAt = along(event.clientX);
    const at = Math.round(dragAt * stops);
    const waits = !!options[at]?.apart && at !== index;
    near(waits ? at : undefined);
    choose(waits ? last : at);
  }
  // The thumb settles on the stop nearest to where it was let go.
  function release(event: PointerEvent) {
    if (event.pointerId !== pointer) return;
    pointer = undefined;
    dragging = false;
    near();
  }

  function keys(event: KeyboardEvent) {
    if (event.key === 'End' && index < last) {
      event.preventDefault();
      choose(last);
      return;
    }
    if (event.key !== 'Escape' && event.key !== 'Enter') return;
    event.preventDefault();
    event.stopPropagation();
    onclose?.();
  }

  $effect(() => {
    if (!names || !room) return;
    const step = (room - thumb) / stops;
    const gap = 3 * appearance.textScale;
    const boxes = [...names.children].slice(0, options.length).map((name, i) => {
      const width = name.getBoundingClientRect().width;
      const inward = Math.max(0, width / 2 - reach);
      const middle = i * step + (i === 0 ? inward : i === options.length - 1 ? -inward : 0);
      return { left: middle - width / 2, right: middle + width / 2 };
    });
    let count = 1;
    while (boxes.some((box, i) => i >= count && box.left - boxes[i - count].right < gap)) count++;
    lines = count;
  });

  // Setting the value before a larger maximum clamps it, so it is put right once both are set.
  $effect(() => {
    const at = String(index);
    if (input && input.value !== at) input.value = at;
  });
</script>

<div
  class="choice-slider"
  class:dragging
  style:--thumb={`${thumb}px`}
  style:--reach={`${reach}px`}
  style:--stops={stops}
  style:--progress={progress}
>
  <div
    class="slider-area"
    role="presentation"
    onpointerdown={press}
    onpointermove={move}
    onpointerup={release}
    onpointercancel={release}
    onlostpointercapture={release}
    onmousedown={keepFocus}
  >
    <div class="slider-track" bind:this={track}>
      <span class="slider-line" aria-hidden="true"><span class="slider-fill"></span></span>
      {#each options as option, i (option.id)}<span
          class="slider-stop"
          class:reached={i <= index}
          style:--stop={i}
          aria-hidden="true"
        ></span>{/each}
      <span class="slider-runner" aria-hidden="true"><span class="slider-thumb"></span></span>
      <input
        bind:this={input}
        type="range"
        min="0"
        max={options.length - 1}
        step="1"
        value={index}
        aria-label={label}
        aria-valuetext={options[index]?.name}
        oninput={(event) => choose(event.currentTarget.valueAsNumber)}
        onkeydown={keys}
        {onblur}
      />
    </div>
    <div
      class="slider-names"
      style:--lines={lines}
      bind:this={names}
      bind:clientWidth={room}
      aria-hidden="true"
    >
      {#each options as option, i (option.id)}<span
          data-stop={i}
          title={option.title}
          class:chosen={i === index}
          class:nearing={i === nearing}
          style:--stop={i}
          style:--line={i % lines}>{option.name}</span
        >{/each}
    </div>
  </div>
</div>

<style>
  .choice-slider {
    --track-height: 28px;
    padding: 6px 20px 10px;
    user-select: none;
    -webkit-user-select: none;
  }
  .slider-area {
    cursor: pointer;
    /* The slider takes a sideways drag; nothing scrolls under it. */
    touch-action: none;
  }
  .slider-track {
    position: relative;
    height: var(--track-height);
  }
  .slider-line {
    position: absolute;
    top: 50%;
    left: calc(var(--thumb) / 2);
    right: calc(var(--thumb) / 2);
    height: 6px;
    margin-top: -3px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--border-strong);
  }
  /* The fill and the thumb glide to the chosen stop and follow a drag at once. */
  .slider-fill {
    position: absolute;
    inset: 0;
    background: var(--accent-strong);
    transform: scaleX(var(--progress));
    transform-origin: left center;
    transition: transform var(--duration-slow) var(--ease-out);
  }
  .slider-stop {
    position: absolute;
    top: 50%;
    left: calc(var(--thumb) / 2 + (100% - var(--thumb)) * var(--stop) / var(--stops));
    width: 10px;
    height: 10px;
    margin: -5px 0 0 -5px;
    border-radius: 50%;
    /* Opaque, so a dot reads as one shape over the track. */
    background: var(--text-faint);
    transition: background-color var(--duration-slow) ease;
  }
  .slider-stop.reached {
    background: var(--accent-strong);
  }
  /* As wide as the thumb travels, so moving it by its own width moves the thumb to the end. */
  .slider-runner {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    width: calc(100% - var(--thumb));
    transform: translateX(calc(var(--progress) * 100%));
    transition: transform var(--duration-slow) var(--ease-out);
    pointer-events: none;
  }
  .slider-thumb {
    position: absolute;
    top: 50%;
    left: 0;
    width: var(--thumb);
    height: var(--thumb);
    margin-top: calc(var(--thumb) / -2);
    border-radius: 50%;
    background: var(--accent-strong);
    box-shadow: 0 0 0 3px var(--surface-overlay);
    transition:
      scale var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) ease;
  }
  .slider-area:hover .slider-thumb {
    scale: 1.1;
  }
  .dragging .slider-fill,
  .dragging .slider-runner {
    transition: none;
  }
  .dragging .slider-thumb {
    scale: 1.2;
    box-shadow:
      0 0 0 3px var(--surface-overlay),
      0 0 0 7px var(--focus-glow);
  }
  .choice-slider:has(input:focus-visible) .slider-thumb {
    box-shadow:
      0 0 0 3px var(--surface-overlay),
      0 0 0 5px var(--focus-ring);
  }
  /* The input keeps the keys and what assistive technology reads; the page draws the rest. */
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    pointer-events: none;
  }
  .slider-names {
    --name-height: calc(18px * var(--text-scale));
    position: relative;
    height: calc(var(--lines) * var(--name-height));
    margin-top: 2px;
  }
  .slider-names > span {
    position: absolute;
    top: calc(var(--line) * var(--name-height));
    left: calc(var(--thumb) / 2 + (100% - var(--thumb)) * var(--stop) / var(--stops));
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: var(--name-height);
    white-space: nowrap;
    translate: -50% 0;
    transition: color var(--duration-slow) ease;
  }
  /* The first and last names stay within the popover. */
  .slider-names > :first-child {
    translate: max(-50%, -1 * var(--reach)) 0;
  }
  .slider-names > :last-child:not(:first-child) {
    translate: min(-50%, var(--reach) - 100%) 0;
  }
  .slider-names > .chosen {
    color: var(--text);
  }
  /* Lights up as a drag rests on it, for as long as that takes (`REST_MS`). */
  .slider-names > .nearing {
    color: var(--text);
    transition-duration: 500ms;
  }
  @media (max-width: 650px) {
    .choice-slider {
      --track-height: 40px;
    }
    .slider-names {
      --name-height: calc(20px * var(--text-scale));
    }
    .slider-names > span {
      font-size: var(--text-sm);
    }
  }
</style>
