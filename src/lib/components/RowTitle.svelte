<script lang="ts">
  import { appearance } from '$lib/appearance.svelte';
  import type { RowStand } from '$lib/row-stand';
  import { rowLit } from '$lib/row-ways';
  // The name of a row in the sidebar. While its chat works a light goes over the letters, where the
  // rows have it (src/lib/row-ways.ts), and those of one that is marked can be lit themselves.
  let { title, stand, marked = false }: { title: string; stand?: RowStand; marked?: boolean } =
    $props();
  const ways = $derived(appearance.settings.rows);
  const letters = $derived(marked ? rowLit(ways).letters : undefined);
  const swept = $derived(stand === 'works' && ways.work.includes('sweep'));
  /** Over names in full color it is another color, and goes down the list at a slant (src/lib/name-places.ts). */
  const full = $derived(ways.work.includes('full'));

  /** Every name's light is at the same place, whenever its chat began. */
  function together(event: AnimationEvent & { currentTarget: HTMLElement }) {
    for (const own of event.currentTarget.getAnimations({ subtree: true })) own.startTime = 0;
  }
</script>

<!-- The light is a window that goes over a brighter copy of the name, which goes back as far
     behind it and so stays where the name is: transforms alone move. -->
<span class="row-title"
  ><span class:lit={letters} style:background-image={letters}>{title}</span>{#if swept}<i
      class={['row-sweep', full && 'full']}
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
      0 0 / var(--wide) 100% no-repeat;
    --wide: 180px;
    --takes: 3.8s;
    --late: 0s;
  }
  /* Wide enough to be seen as another color. All began a round ago, so that none waits for its turn. */
  .row-sweep.full {
    --wide: 212px;
    --takes: 4.2s;
    --late: calc(var(--place, 0) * 0.14s - 4.2s);
    mask-image: linear-gradient(90deg, transparent, #000 84px, #000 128px, transparent);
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
      animation: row-sweep var(--takes) linear var(--late) infinite;
    }
    :global(:root.sidebar-motion) .row-sweep::before {
      animation: row-sweep-back var(--takes) linear var(--late) infinite;
    }
  }
  @keyframes row-sweep {
    from {
      transform: translateX(calc(-1 * var(--wide)));
    }
    70%,
    to {
      transform: translateX(calc(590px - var(--wide)));
    }
  }
  @keyframes row-sweep-back {
    from {
      transform: translateX(var(--wide));
    }
    70%,
    to {
      transform: translateX(calc(var(--wide) - 590px));
    }
  }
</style>
