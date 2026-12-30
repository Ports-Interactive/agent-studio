<script lang="ts">
  import { appearance } from '$lib/appearance.svelte';
  import type { RowStand } from '$lib/row-stand';
  import { rowLit } from '$lib/row-ways';
  // The name of a row in the sidebar. While its chat works a light in the color of that goes over
  // the letters, where the rows have it (src/lib/row-ways.ts), and those of one that is marked can
  // be lit themselves.
  let { title, stand, marked = false }: { title: string; stand?: RowStand; marked?: boolean } =
    $props();
  const ways = $derived(appearance.settings.rows);
  const letters = $derived(marked ? rowLit(ways).letters : undefined);
  const swept = $derived(stand === 'works' && ways.work.includes('sweep'));

  /** Every name's light is at the same place, whenever its chat began. */
  function together(event: AnimationEvent & { currentTarget: HTMLElement }) {
    for (const light of event.currentTarget.getAnimations({ subtree: true })) light.startTime = 0;
  }
</script>

<!-- The light is a window that goes over a brighter copy of the name, which goes back as far
     behind it and so stays where the name is: transforms alone move. -->
<span class="row-title"
  ><span class:lit={letters} style:background-image={letters}>{title}</span>{#if swept}<i
      class="row-sweep"
      data-title={title}
      aria-hidden="true"
      onanimationstart={together}
    ></i>{/if}</span
>

<style>
  .row-title {
    position: relative;
  }
  .row-title > span {
    display: block;
    width: fit-content;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .lit {
    background-clip: text;
    -webkit-text-fill-color: transparent;
  }
  .row-sweep {
    display: none;
    position: absolute;
    inset: 0;
    color: var(--row-core);
    font-style: normal;
    pointer-events: none;
    mask: linear-gradient(
        90deg,
        transparent,
        rgb(0 0 0 / 0.8) 36%,
        #000 50%,
        rgb(0 0 0 / 0.8) 64%,
        transparent
      )
      0 0 / 180px 100% no-repeat;
  }
  .row-sweep::before {
    content: attr(data-title);
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(:root.sidebar-motion) .row-sweep {
      display: block;
      animation: row-sweep 3.8s linear infinite;
    }
    :global(:root.sidebar-motion) .row-sweep::before {
      animation: row-sweep-back 3.8s linear infinite;
    }
  }
  @keyframes row-sweep {
    from {
      transform: translateX(-180px);
    }
    70%,
    to {
      transform: translateX(410px);
    }
  }
  @keyframes row-sweep-back {
    from {
      transform: translateX(180px);
    }
    70%,
    to {
      transform: translateX(-410px);
    }
  }
</style>
