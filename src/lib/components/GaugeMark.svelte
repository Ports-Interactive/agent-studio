<script lang="ts">
  // The gauge of a chat that reserves this computer, at the end of its row in the sidebar, and of
  // the sidebar's footer (requested 2026-12-06): while the chat waits for its window to open the
  // needle rests low and sways, once it measures the needle swings up and keeps reading, and with
  // nothing reserved it stands still. The needle is an element of its own, so it turns by its
  // transform alone; with motion reduced or turned off in Settings (`sidebarMoves`) it stands
  // still, low while waiting and up while measuring.
  let {
    size = 14,
    reading = 'still',
    class: className = '',
  }: {
    size?: number;
    reading?: 'still' | 'waiting' | 'measuring';
    class?: string;
  } = $props();
</script>

<i
  class={['gauge', className, { measuring: reading === 'measuring' }]}
  data-reading={reading}
  style:--size={`${size}px`}
  aria-hidden="true"
  ><svg class="dial" viewBox="0 0 24 24"><path d="M3.34 19a10 10 0 1 1 17.32 0" /></svg><svg
    class="needle"
    viewBox="0 0 24 24"><path d="m12 14 4-4" /></svg
  ></i
>

<style>
  .gauge {
    position: relative;
    display: inline-block;
    flex: none;
    width: var(--size);
    height: var(--size);
    font-style: normal;
    /* It grows with the controls it stands in, as the app's icons do (`.lucide`). */
    zoom: var(--control-scale);
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* It turns about the dial's centre, where the needle starts (12, 14). */
  .needle {
    transform-origin: 50% 58.333%;
  }
  [data-reading='waiting'] .needle {
    transform: rotate(-120deg);
  }
  :global(:root.sidebar-motion) [data-reading='waiting'] .needle {
    animation: idle 2.6s ease-in-out infinite alternate;
  }
  :global(:root.sidebar-motion) [data-reading='measuring'] .needle {
    animation:
      rise 0.7s cubic-bezier(0.34, 1.45, 0.64, 1) both,
      read 1.9s ease-in-out 0.7s infinite;
  }
  @keyframes idle {
    from {
      transform: rotate(-128deg);
    }
    to {
      transform: rotate(-108deg);
    }
  }
  @keyframes rise {
    from {
      transform: rotate(-120deg);
    }
    to {
      transform: rotate(0deg);
    }
  }
  @keyframes read {
    0%,
    100% {
      transform: rotate(0deg);
    }
    14% {
      transform: rotate(12deg);
    }
    30% {
      transform: rotate(-10deg);
    }
    46% {
      transform: rotate(7deg);
    }
    62% {
      transform: rotate(-7deg);
    }
    80% {
      transform: rotate(14deg);
    }
  }
</style>
