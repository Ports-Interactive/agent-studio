<script lang="ts">
  import { tick } from 'svelte';
  import { Pipette, RotateCcw } from '@lucide/svelte';
  import { anchorPopover } from '$lib/anchorPopover';
  import { appearance } from '$lib/appearance.svelte';
  import { fromHsv, parseColor, toHex, toHsv, type Hsv } from '$lib/colors';
  import { keepFocus } from '$lib/keep-focus';
  import { desktop } from '$lib/transport';
  import ValueSlider from './ValueSlider.svelte';

  // A color, which opens its picker: saturation across and brightness up, the hue below, the color
  // as text, one taken off the screen where the browser can, and colors to start from.
  let {
    label,
    value,
    shown = value,
    compact = false,
    suggestions = [],
    onchange,
    onreset,
  }: {
    label: string;
    /** The color as #rrggbb. */
    value: string;
    /** What shows in its place when that would be hard to read. */
    shown?: string;
    /** Leaves the color as text to the picker. */
    compact?: boolean;
    suggestions?: { name: string; color: string }[];
    onchange: (value: string) => void;
    /** Gives back the color it had before it was changed. */
    onreset?: () => void;
  } = $props();
  const id = $props.id();
  let root: HTMLDivElement;
  let trigger = $state<HTMLButtonElement>();
  let area = $state<HTMLDivElement>();
  let open = $state(false);
  let typing = $state<string>();

  // A gray has no hue and black no saturation, so where the picker stands is kept beside the color
  // and read from it only once something else changed it.
  let picked = $state.raw<Hsv>({ h: 0, s: 0, v: 0 });
  const at = $derived.by(() => {
    if (toHex(fromHsv(picked)) === value) return picked;
    const next = toHsv(parseColor(value)!);
    return next.s === 0 ? { ...next, h: picked.h } : next;
  });
  const percent = (share: number) => `${Math.round(share * 100)}%`;
  const within = (share: number) => Math.min(1, Math.max(0, share));

  function pick(change: Partial<Hsv>) {
    picked = { ...at, ...change };
    typing = undefined;
    const color = toHex(fromHsv(picked));
    if (color !== value) onchange(color);
  }
  function take(text: string) {
    const color = parseColor(text);
    if (color && toHex(color) !== value) onchange(toHex(color));
    return !!color;
  }

  async function show() {
    open = true;
    typing = undefined;
    await tick();
    area?.focus({ preventScroll: true });
  }
  function close() {
    trigger?.focus({ preventScroll: true });
    open = false;
  }
  function left(event: FocusEvent) {
    // Another window may have the color to copy, so leaving this one keeps the picker open.
    if (document.hasFocus() && !root.contains(event.relatedTarget as Node | null)) open = false;
  }

  let pointer: number | undefined;
  function drag(event: PointerEvent) {
    if (event.pointerId !== pointer || !area) return;
    const box = area.getBoundingClientRect();
    pick({
      s: within((event.clientX - box.left) / box.width),
      v: within(1 - (event.clientY - box.top) / box.height),
    });
  }
  function press(event: PointerEvent) {
    if (event.button !== 0 || !area) return;
    event.preventDefault();
    area.focus({ preventScroll: true });
    pointer = event.pointerId;
    try {
      area.setPointerCapture(pointer);
    } catch {
      // A pointer the browser no longer tracks still picks where it pressed.
    }
    drag(event);
  }
  function areaKeys(event: KeyboardEvent) {
    const step = event.shiftKey ? 0.1 : 0.01;
    const { s, v } = at;
    if (event.key === 'ArrowRight') pick({ s: within(s + step) });
    else if (event.key === 'ArrowLeft') pick({ s: within(s - step) });
    else if (event.key === 'ArrowUp') pick({ v: within(v + step) });
    else if (event.key === 'ArrowDown') pick({ v: within(v - step) });
    else if (event.key === 'PageUp') pick({ v: within(v + 0.1) });
    else if (event.key === 'PageDown') pick({ v: within(v - 0.1) });
    else if (event.key === 'Home') pick({ s: 0 });
    else if (event.key === 'End') pick({ s: 1 });
    else return;
    event.preventDefault();
  }

  // Chromium lets a page ask for a color from anywhere on the screen. WebView2 only names it, and
  // calls each one off at once.
  type Dropper = new () => { open(): Promise<{ sRGBHex: string }> };
  const EyeDropper = desktop() ? undefined : (globalThis as { EyeDropper?: Dropper }).EyeDropper;
  async function fromScreen() {
    if (!EyeDropper) return;
    try {
      take((await new EyeDropper().open()).sRGBHex);
    } catch {
      // Escape, or a browser that names the interface without offering it.
    }
  }
</script>

<svelte:document
  onpointerdown={(event) => {
    if (open && !root.contains(event.target as Node)) open = false;
  }}
/>

<div class="color-picker" bind:this={root}>
  <button
    bind:this={trigger}
    type="button"
    class="well"
    class:expanded={open}
    aria-label={`${label}, ${value}`}
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-controls={open ? `${id}-picker` : undefined}
    onmousedown={(event) => {
      // Focus stays in the open picker until the click closes it.
      if (open) keepFocus(event);
    }}
    onclick={() => (open ? close() : void show())}
    onblur={left}
  >
    <span class="swatch" style:background={value} aria-hidden="true"></span>
    <span class="well-name"
      >{label}{#if !compact}<small>{value}</small>{/if}</span
    >
  </button>
  {#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="picker"
      id={`${id}-picker`}
      role="dialog"
      tabindex="-1"
      aria-label={label}
      popover="manual"
      style:--hue={at.h}
      style:--thumb-color={`hsl(${at.h} 100% 50%)`}
      use:anchorPopover={{ trigger: trigger!, width: 244 * appearance.controlScale }}
      onkeydown={(event) => {
        if (event.key !== 'Escape' || event.defaultPrevented) return;
        event.preventDefault();
        event.stopPropagation();
        // What was typed and not taken yet goes.
        typing = undefined;
        close();
      }}
    >
      <div class="picker-top">
        <div
          bind:this={area}
          class="area"
          role="slider"
          tabindex="0"
          aria-label="Saturation and brightness"
          aria-valuenow={Math.round(at.s * 100)}
          aria-valuemin="0"
          aria-valuemax="100"
          aria-valuetext={`Saturation ${percent(at.s)}, brightness ${percent(at.v)}`}
          onpointerdown={press}
          onpointermove={drag}
          onpointerup={() => (pointer = undefined)}
          onpointercancel={() => (pointer = undefined)}
          onkeydown={areaKeys}
          onblur={left}
        >
          <span
            class="area-thumb"
            style:left={percent(at.s)}
            style:top={percent(1 - at.v)}
            style:background={value}
            aria-hidden="true"
          ></span>
        </div>
        <ValueSlider
          label="Hue"
          hue
          value={Math.round(at.h) % 360}
          least={0}
          most={359}
          step={1}
          valueText={`${Math.round(at.h) % 360}°`}
          onchange={(h) => pick({ h })}
          onblur={left}
        />
      </div>
      <div class="picker-rest">
        <div class="entry">
          <input
            type="text"
            aria-label={`${label} as text`}
            spellcheck="false"
            autocomplete="off"
            autocapitalize="off"
            value={typing ?? value}
            oninput={(event) => {
              typing = event.currentTarget.value;
              // Three digits may be the start of six, so those wait until the field is left.
              if (/^#?[0-9a-f]{6}$/i.test(typing.trim())) take(typing);
            }}
            onkeydown={(event) => {
              if (event.key !== 'Enter' || event.isComposing) return;
              event.preventDefault();
              if (typing === undefined || take(typing)) close();
            }}
            onblur={(event) => {
              if (typing !== undefined) take(typing);
              typing = undefined;
              left(event);
            }}
          />
          {#if EyeDropper}<button
              type="button"
              class="icon-button"
              aria-label="Pick from the screen"
              title="Pick from the screen"
              onclick={fromScreen}
              onblur={left}><Pipette size={15} /></button
            >{/if}
          {#if onreset}<button
              type="button"
              class="icon-button"
              aria-label={`Reset ${label.toLowerCase()}`}
              title="Reset"
              onclick={() => {
                onreset();
                // The button goes with what it undid.
                area?.focus({ preventScroll: true });
              }}
              onblur={left}><RotateCcw size={15} /></button
            >{/if}
        </div>
        {#if suggestions.length}<div class="suggestions" role="group" aria-label="Suggestions">
            {#each suggestions as { name, color } (color)}<button
                type="button"
                aria-label={name}
                aria-pressed={color === value}
                title={name}
                style:--swatch={color}
                onclick={() => onchange(color)}
                onblur={left}
              ></button>{/each}
          </div>{/if}
        {#if shown !== value}<p class="picker-note" role="status">
            <span class="swatch small" style:background={shown} aria-hidden="true"></span>Shown as {shown}
            to stay readable
          </p>{/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .color-picker {
    min-width: 0;
  }
  .well {
    width: 100%;
    min-height: calc(34px * var(--control-scale));
    padding: 5px 8px;
    gap: 9px;
    justify-content: flex-start;
    border-radius: var(--radius-md);
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
    text-align: left;
  }
  .well:hover {
    background: var(--hover);
  }
  .well.expanded {
    background: var(--active);
    color: var(--text);
  }
  .swatch {
    flex-shrink: 0;
    width: 22px;
    height: 22px;
    border: 1px solid var(--border-hover);
    border-radius: var(--radius-sm);
  }
  .swatch.small {
    width: 14px;
    height: 14px;
    border-radius: var(--radius-xs);
  }
  .well-name {
    display: grid;
    min-width: 0;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .well-name small {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    font-weight: 400;
  }
  .picker {
    position: fixed;
    inset: auto;
    margin: 0;
    padding: 10px;
    overflow-y: auto;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xl);
    background: var(--surface-overlay);
    box-shadow: var(--shadow-lg);
    color: var(--text);
  }
  .picker:focus-visible {
    outline: none;
  }
  .picker:popover-open {
    display: grid;
    gap: 10px;
    animation: picker-in var(--duration-fast) ease;
  }
  .picker-top,
  .picker-rest {
    display: grid;
    gap: 10px;
    min-width: 0;
  }
  .area {
    position: relative;
    height: calc(140px * var(--control-scale));
    border-radius: var(--radius-md);
    background:
      linear-gradient(to top, hsl(0 0% 0%), transparent),
      linear-gradient(to right, hsl(0 0% 100%), transparent), hsl(var(--hue) 100% 50%);
    cursor: crosshair;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
  }
  .area-thumb {
    position: absolute;
    width: 16px;
    height: 16px;
    border: 2px solid var(--on-solid);
    border-radius: 50%;
    box-shadow: var(--shadow-md);
    translate: -50% -50%;
    pointer-events: none;
  }
  .entry {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .entry input {
    flex: 1;
    padding: 5px 9px;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .suggestions {
    display: grid;
    grid-template-columns: repeat(10, minmax(0, 1fr));
    gap: 6px;
  }
  .suggestions button {
    aspect-ratio: 1;
    padding: 0;
    border-radius: 50%;
    background: var(--swatch);
  }
  .suggestions button:hover {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--swatch) 32%, transparent);
  }
  .suggestions button[aria-pressed='true'] {
    box-shadow:
      0 0 0 2px var(--surface-overlay),
      0 0 0 3.5px var(--swatch);
  }
  .picker-note {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    line-height: 1.4;
  }
  @keyframes picker-in {
    from {
      opacity: 0;
    }
  }
  @media (max-width: 650px) {
    .well {
      min-height: 44px;
    }
    .area {
      height: 180px;
    }
    .suggestions {
      grid-template-columns: repeat(5, minmax(0, 36px));
      justify-content: space-between;
      gap: 10px;
    }
    .entry .icon-button {
      width: 44px;
      height: 44px;
    }
  }
</style>
