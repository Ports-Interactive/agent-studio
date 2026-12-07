<script lang="ts">
  // A value along a line. The native slider, unseen over the drawn one, keeps the pointer, the
  // keys and what assistive technology reads.
  let {
    label,
    value,
    least,
    most,
    step,
    valueText,
    hue = false,
    onchange,
    onblur,
  }: {
    label: string;
    value: number;
    least: number;
    most: number;
    step: number;
    valueText: string;
    /** Draws the hues along the line, and the thumb in `--thumb-color`; otherwise the line fills
     * from its middle. */
    hue?: boolean;
    onchange: (value: number) => void;
    onblur?: (event: FocusEvent) => void;
  } = $props();
  const progress = $derived((value - least) / (most - least));
</script>

<div class="value-slider" class:hue style:--progress={progress}>
  <span class="line" aria-hidden="true"
    >{#if !hue}<span class="fill"></span>{/if}</span
  >
  {#if !hue}<span class="middle" aria-hidden="true"></span>{/if}
  <span class="thumb" aria-hidden="true"></span>
  <input
    type="range"
    min={least}
    max={most}
    {step}
    {value}
    aria-label={label}
    aria-valuetext={valueText}
    oninput={(event) => onchange(event.currentTarget.valueAsNumber)}
    {onblur}
  />
</div>

<style>
  /* Its own width, in container units, is how far the thumb travels. */
  .value-slider {
    --thumb: 16px;
    position: relative;
    flex: 1;
    min-width: 72px;
    height: 24px;
    container-type: inline-size;
  }
  .line {
    position: absolute;
    top: 50%;
    left: calc(var(--thumb) / 2);
    right: calc(var(--thumb) / 2);
    height: 4px;
    margin-top: -2px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--border-strong);
  }
  .hue .line {
    left: 0;
    right: 0;
    height: 12px;
    margin-top: -6px;
    border-radius: var(--radius-full);
    background: linear-gradient(
      to right,
      hsl(0 100% 50%) calc(var(--thumb) / 2),
      hsl(60 100% 50%),
      hsl(120 100% 50%),
      hsl(180 100% 50%),
      hsl(240 100% 50%),
      hsl(300 100% 50%),
      hsl(360 100% 50%) calc(100% - var(--thumb) / 2)
    );
  }
  .fill {
    position: absolute;
    inset: 0;
    background: var(--accent-strong);
    transform: translateX(calc(min(0.5, var(--progress)) * 100%))
      scaleX(calc(max(0.5, var(--progress)) - min(0.5, var(--progress))));
    transform-origin: left center;
  }
  .middle {
    position: absolute;
    top: 50%;
    left: 50%;
    width: 2px;
    height: 10px;
    margin: -5px 0 0 -1px;
    border-radius: 1px;
    background: var(--border-hover);
  }
  .thumb {
    position: absolute;
    top: 50%;
    left: 0;
    width: var(--thumb);
    height: var(--thumb);
    margin-top: calc(var(--thumb) / -2);
    border-radius: 50%;
    background: var(--accent-strong);
    translate: calc(var(--progress) * (100cqw - var(--thumb))) 0;
    pointer-events: none;
    transition:
      scale var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) ease;
  }
  .hue .thumb {
    border: 2px solid var(--on-solid);
    background: var(--thumb-color);
    box-shadow: var(--shadow-md);
  }
  .value-slider:hover .thumb {
    scale: 1.1;
  }
  .value-slider:has(input:focus-visible) .thumb {
    box-shadow:
      0 0 0 2px var(--surface-overlay),
      0 0 0 4px var(--focus-ring);
  }
  /* Its thumb is as wide as the drawn one, so a press lands where the drawn line shows it. */
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    appearance: none;
    -webkit-appearance: none;
    background: transparent;
    cursor: pointer;
    touch-action: pan-y;
  }
  .hue input {
    touch-action: none;
  }
  input::-webkit-slider-thumb {
    width: var(--thumb);
    height: 24px;
    -webkit-appearance: none;
  }
  input::-moz-range-thumb {
    width: var(--thumb);
    height: 24px;
    border: 0;
  }
  @media (max-width: 650px) {
    .value-slider {
      --thumb: 22px;
      height: 36px;
    }
    input::-webkit-slider-thumb {
      height: 36px;
    }
    .hue .line {
      height: 16px;
      margin-top: -8px;
    }
  }
</style>
