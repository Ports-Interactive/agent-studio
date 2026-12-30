<script lang="ts">
  import { appearance } from '$lib/appearance.svelte';
  import { rowLit } from '$lib/row-ways';
  // The lights beside a row that is marked, which lie beneath all rows of its list
  // (src/lib/row-ways.ts): its container has the color in `--is`, and its list is a layer of its own.
  const lights = $derived(rowLit(appearance.settings.rows).each);
</script>

{#each lights as { kind, style } (kind)}<i class={['row-light', kind]} {style} aria-hidden="true"
  ></i>{/each}

<style>
  .row-light {
    position: absolute;
    z-index: -1;
    inset: 0;
    border-radius: var(--radius-sm);
    pointer-events: none;
  }
  .rim-in {
    inset: 1px;
    border-radius: calc(var(--radius-sm) - 1px);
  }
  .line {
    inset: auto 7px 0;
    height: 1px;
    border-radius: 1px;
  }
  :is(.strip, .halo) {
    inset: 50% auto auto;
    border-radius: 0;
    translate: 0 -50%;
  }
  /* It lies along the edge of the sidebar. */
  .strip {
    height: 68px;
  }
  .strip.left {
    left: calc(var(--row-left) * -1);
  }
  .strip.right {
    right: calc(var(--row-right) * -1);
  }
  .strip::after {
    content: '';
    position: absolute;
    top: 50%;
    width: 2px;
    height: 17px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--is) 78%, white);
    box-shadow: 0 0 5px color-mix(in srgb, var(--is) 75%, transparent);
    translate: 0 -50%;
  }
  .strip.left::after {
    left: 0;
  }
  .strip.right::after {
    right: 0;
  }
  .halo.left {
    left: var(--halo-in);
  }
  /* What stands at the row's end, as its button to move the chat to History, takes it along. */
  .halo.right {
    right: calc(var(--halo-in) + var(--row-acts, 0px));
  }
  :global(.is-dim) > .row-light:not(.rim-in) {
    opacity: 0.38;
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(:root.sidebar-motion[data-row-light~='breath'] .is-new:not(.is-dim))
      > .row-light:not(.rim-in) {
      animation: row-dims 3.4s ease-in-out infinite;
    }
  }
  @keyframes row-dims {
    50% {
      opacity: 0.3;
    }
  }
</style>
