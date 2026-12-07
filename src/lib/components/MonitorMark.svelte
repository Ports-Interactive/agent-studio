<script lang="ts">
  // A chat whose Claude Monitor still watches this computer, at the end of its row in the sidebar
  // (requested 2026-12-06): a pulse of light runs along the trace, again and again while it
  // watches, as across a monitor's screen. The light is a copy of the trace seen through a window
  // that slides across while the copy slides back, both of them boxes around their icons rather
  // than icons (Spinner.svelte), so it moves by transforms alone; with motion reduced or turned off
  // in Settings (`sidebarMoves`) the trace stands lit.
  let { size = 14, class: className = '' }: { size?: number; class?: string } = $props();
  const trace =
    'M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2';
</script>

<i class={['monitor', className]} style:--size={`${size}px`} aria-hidden="true"
  ><svg class="trace" viewBox="0 0 24 24"><path d={trace} /></svg><span class="window"
    ><i class="lit"><svg viewBox="0 0 24 24"><path d={trace} /></svg></i></span
  ></i
>

<style>
  .monitor {
    position: relative;
    display: inline-block;
    flex: none;
    width: var(--size);
    height: var(--size);
    font-style: normal;
    /* It grows with the controls it stands in, as the app's icons do (`.lucide`). */
    zoom: var(--control-scale);
  }
  svg,
  .lit {
    position: absolute;
    top: 0;
    left: 0;
    width: var(--size);
    height: var(--size);
  }
  svg {
    overflow: visible;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .window {
    display: none;
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(:root.sidebar-motion) .monitor > .trace {
      opacity: 0.4;
    }
    /* Half the mark wide, soft at both edges, it crosses from left to right and rests a moment
       out of sight. */
    :global(:root.sidebar-motion) .window {
      position: absolute;
      top: -2px;
      bottom: -2px;
      left: 0;
      display: block;
      width: 50%;
      overflow: hidden;
      -webkit-mask-image: linear-gradient(90deg, transparent, #000 40%, #000 65%, transparent);
      mask-image: linear-gradient(90deg, transparent, #000 40%, #000 65%, transparent);
      animation: cross 1.9s linear infinite;
    }
    :global(:root.sidebar-motion) .lit {
      top: 2px;
      animation: stay 1.9s linear infinite;
    }
  }
  @keyframes cross {
    0% {
      transform: translateX(-100%);
    }
    74%,
    100% {
      transform: translateX(200%);
    }
  }
  @keyframes stay {
    0% {
      transform: translateX(50%);
    }
    74%,
    100% {
      transform: translateX(-100%);
    }
  }
</style>
