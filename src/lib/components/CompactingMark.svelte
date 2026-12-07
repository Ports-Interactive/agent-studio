<script lang="ts">
  // A chat compacting its context, at the end of its row in the sidebar (requested 2026-12-06): two
  // chevrons press a line flat, again and again for as long as the compaction runs, as the context
  // is pressed into a summary. Each part is an element of its own, with its icon inside it rather
  // than one itself (Spinner.svelte), so the press moves transforms alone; with motion reduced or
  // turned off in Settings (`sidebarMoves`) it stands still.
  let { size = 14, class: className = '' }: { size?: number; class?: string } = $props();
</script>

<i class={['compacting', className]} style:--size={`${size}px`} aria-hidden="true"
  ><i class="top"><svg viewBox="0 0 24 24"><path d="m8 2.5 4 4 4-4" /></svg></i><i class="line"
    ><svg viewBox="0 0 24 24"><path d="M5 12h14" /></svg></i
  ><i class="bottom"><svg viewBox="0 0 24 24"><path d="m8 21.5 4-4 4 4" /></svg></i></i
>

<style>
  .compacting {
    position: relative;
    display: inline-block;
    flex: none;
    width: var(--size);
    height: var(--size);
    font-style: normal;
    /* It grows with the controls it stands in, as the app's icons do (`.lucide`). */
    zoom: var(--control-scale);
  }
  .compacting > i {
    position: absolute;
    inset: 0;
  }
  svg {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
    fill: none;
    stroke: currentColor;
    stroke-width: 2.25;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* The chevrons close in, hold a beat while the line squashes wider and thinner under them, and
     let go. They stop short of the line, so the mark never reads as a star. */
  :global(:root.sidebar-motion) .top {
    animation: press-down 1.5s ease-in-out infinite;
  }
  :global(:root.sidebar-motion) .bottom {
    animation: press-up 1.5s ease-in-out infinite;
  }
  :global(:root.sidebar-motion) .line {
    animation: flatten 1.5s ease-in-out infinite;
  }
  @keyframes press-down {
    0%,
    100% {
      transform: translateY(0);
    }
    36%,
    60% {
      transform: translateY(1px);
    }
  }
  @keyframes press-up {
    0%,
    100% {
      transform: translateY(0);
    }
    36%,
    60% {
      transform: translateY(-1px);
    }
  }
  @keyframes flatten {
    0%,
    100% {
      transform: scale(1, 1);
    }
    40%,
    60% {
      transform: scale(1.3, 0.72);
    }
  }
</style>
