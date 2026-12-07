<script lang="ts">
  // A chat waiting for this computer, a build slot, room to run or its turn, at the end of its row
  // in the sidebar (requested 2026-12-06): sand runs from the hourglass's top to its bottom, and
  // the hourglass turns over, again and again while the chat waits. The sand left below falls to
  // the neck as it turns, where the sand above starts, so each turn begins as the last one did.
  // Each part is an element of its own, with its icon inside it rather than one itself
  // (Spinner.svelte), so everything moves by transforms and opacity alone; with motion reduced or
  // turned off in Settings (`sidebarMoves`) it stands still, the sand half run.
  let { size = 14, class: className = '' }: { size?: number; class?: string } = $props();
</script>

<i class={['hourglass', className]} style:--size={`${size}px`} aria-hidden="true"
  ><i class="glass"
    ><svg class="frame" viewBox="0 0 24 24"
      ><path d="M5 22h14M5 2h14" /><path
        d="M17 22v-4.172a2 2 0 0 0-.586-1.414L12 12l-4.414 4.414A2 2 0 0 0 7 17.828V22"
      /><path d="M7 2v4.172a2 2 0 0 0 .586 1.414L12 12l4.414-4.414A2 2 0 0 0 17 6.172V2" /></svg
    ><i class="sand top"><svg viewBox="0 0 24 24"><path d="M9.2 7.2h5.6L12 10z" /></svg></i><i
      class="sand stream"><svg viewBox="0 0 24 24"><path d="M12 11.5v7" /></svg></i
    ><i class="sand pile"><svg viewBox="0 0 24 24"><path d="M9.2 20.6h5.6L12 17.8z" /></svg></i></i
  ></i
>

<style>
  .hourglass,
  .glass {
    display: inline-block;
    width: var(--size);
    height: var(--size);
    font-style: normal;
  }
  .hourglass {
    position: relative;
    flex: none;
    /* It grows with the controls it stands in, as the app's icons do (`.lucide`). */
    zoom: var(--control-scale);
  }
  .glass,
  .sand,
  svg {
    position: absolute;
    inset: 0;
  }
  svg {
    width: 100%;
    height: 100%;
    overflow: visible;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .sand path {
    fill: currentColor;
    stroke-width: 0.8;
  }
  .stream path {
    fill: none;
    stroke-width: 1;
  }
  /* Still, the sand is half run. The top drains towards the neck, where its tip is (12, 10), and
     the pile grows from the middle of its base (12, 20.6). */
  .top {
    transform-origin: 50% 41.667%;
    transform: scale(0.7);
  }
  .pile {
    transform-origin: 50% 85.833%;
    transform: scale(0.7);
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(:root.sidebar-motion) .glass {
      animation: turn 3s infinite;
    }
    /* The sand runs evenly: what is left above shrinks as the square root of the time left. */
    :global(:root.sidebar-motion) .top {
      animation: drain 3s linear infinite;
    }
    :global(:root.sidebar-motion) .pile {
      animation: fill 3s linear infinite;
    }
    :global(:root.sidebar-motion) .stream {
      animation: stream 3s linear infinite;
    }
  }
  @keyframes turn {
    0%,
    72% {
      transform: rotate(0deg);
      animation-timing-function: cubic-bezier(0.65, 0, 0.35, 1);
    }
    92%,
    100% {
      transform: rotate(180deg);
    }
  }
  @keyframes drain {
    0% {
      transform: scale(1);
    }
    17.5% {
      transform: scale(0.866);
    }
    35% {
      transform: scale(0.707);
    }
    52.5% {
      transform: scale(0.5);
    }
    63% {
      transform: scale(0.316);
    }
    70%,
    100% {
      transform: scale(0);
    }
  }
  /* Full, the pile is the sand above turned over: as the glass turns it slides to the neck. */
  @keyframes fill {
    0% {
      transform: translateY(0) scale(0);
    }
    17.5% {
      transform: translateY(0) scale(0.5);
    }
    35% {
      transform: translateY(0) scale(0.707);
    }
    52.5% {
      transform: translateY(0) scale(0.866);
    }
    70%,
    82% {
      transform: translateY(0) scale(1);
      animation-timing-function: cubic-bezier(0.55, 0, 1, 0.45);
    }
    92%,
    100% {
      transform: translateY(-15.833%) scale(1);
    }
  }
  @keyframes stream {
    0% {
      opacity: 0;
    }
    3%,
    64% {
      opacity: 1;
    }
    70%,
    100% {
      opacity: 0;
    }
  }
</style>
