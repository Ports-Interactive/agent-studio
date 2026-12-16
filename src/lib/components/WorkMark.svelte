<script lang="ts">
  // What a chat has under way on this computer, at the end of its row in the sidebar and in its
  // running reply's card (requested 2026-12-16): a hammer that strikes while it builds, a flask that
  // bubbles while it runs tests, a gamepad that rocks while it runs a game or an editor, and a train
  // that rolls while its branch rides the merge train. Each part is an element of its own, with its
  // icon inside it rather than one itself (Spinner.svelte), so everything moves by transforms and
  // opacity alone; with motion reduced or turned off in Settings (`sidebarMoves`), or `still`, as in
  // the card, it stands.
  import type { PcActiveKind } from '$lib/pc-reservations';
  let {
    kind,
    size = 14,
    still = false,
    class: className = '',
  }: {
    kind: Extract<PcActiveKind, 'build' | 'tests' | 'game' | 'train'>;
    size?: number;
    still?: boolean;
    class?: string;
  } = $props();
</script>

<i
  class={['work', className, { still }]}
  data-kind={kind}
  style:--size={`${size}px`}
  aria-hidden="true"
  >{#if kind === 'build'}<i class="hammer"
      ><svg viewBox="0 0 24 24"
        ><path d="m15 12-9.373 9.373a1 1 0 0 1-3.001-3L12 9" /><path d="m18 15 4-4" /><path
          d="m21.5 11.5-1.914-1.914A2 2 0 0 1 19 8.172v-.344a2 2 0 0 0-.586-1.414l-1.657-1.657A6 6 0 0 0 12.516 3H9l1.243 1.243A6 6 0 0 1 12 8.485V10l2 2h1.172a2 2 0 0 1 1.414.586L18.5 14.5"
        /></svg
      ></i
    >{:else if kind === 'tests'}<svg viewBox="0 0 24 24"
      ><path
        d="M14 2v6a2 2 0 0 0 .245.96l5.51 10.08A2 2 0 0 1 18 22H6a2 2 0 0 1-1.755-2.96l5.51-10.08A2 2 0 0 0 10 8V2"
      /><path d="M8.5 2h7" /></svg
    ><i class="surface"><svg viewBox="0 0 24 24"><path d="M6.453 15h11.094" /></svg></i><i
      class="bubble"><svg viewBox="0 0 24 24"><circle cx="12" cy="11.6" r="1.35" /></svg></i
    >{:else if kind === 'game'}<i class="pad"
      ><svg viewBox="0 0 24 24"
        ><path d="M6 11h4M8 9v4M15 12h.01M18 10h.01" /><path
          d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z"
        /></svg
      ></i
    >{:else}<svg viewBox="0 0 24 24"><path d="m8 18-2.5 3.8M16 18l2.5 3.8" /></svg><i class="train"
      ><svg viewBox="0 0 24 24"
        ><rect width="15" height="15.5" x="4.5" y="2.5" rx="4" /><path
          d="M4.5 10.5h15M8.5 14.25h.01M15.5 14.25h.01"
        /></svg
      ></i
    >{/if}</i
>

<style>
  .work {
    position: relative;
    display: inline-block;
    flex: none;
    width: var(--size);
    height: var(--size);
    font-style: normal;
    /* It grows with the controls it stands in, as the app's icons do (`.lucide`). */
    zoom: var(--control-scale);
  }
  .work > i,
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
  .bubble svg {
    fill: currentColor;
    stroke: none;
  }
  /* The hammer turns about the end of its handle. */
  .hammer {
    transform-origin: 16% 84%;
  }
  .surface {
    transform-origin: 50% 62.5%;
  }
  .pad {
    transform-origin: 50% 58%;
  }
  @media (prefers-reduced-motion: no-preference) {
    /* Two strokes and a rest. */
    :global(:root.sidebar-motion) .work:not(.still) .hammer {
      animation: strike 2.4s infinite;
    }
    /* The liquid sways while a bubble leaves it, again and again. */
    :global(:root.sidebar-motion) .work:not(.still) .surface {
      animation: sway 1.5s ease-in-out infinite alternate;
    }
    :global(:root.sidebar-motion) .work:not(.still) .bubble {
      animation: rise 1.7s linear infinite;
    }
    :global(:root.sidebar-motion) .work:not(.still) .pad {
      animation: rock 2.6s ease-in-out infinite;
    }
    /* The carriage rides over the joints of its rails, which stay. */
    :global(:root.sidebar-motion) .work:not(.still) .train {
      animation: roll 1.1s ease-in-out infinite;
    }
  }
  @keyframes strike {
    0%,
    56%,
    100% {
      transform: rotate(0deg);
    }
    0% {
      animation-timing-function: ease-out;
    }
    14% {
      transform: rotate(-24deg);
      animation-timing-function: cubic-bezier(0.6, 0, 1, 0.6);
    }
    22% {
      transform: rotate(9deg);
      animation-timing-function: ease-out;
    }
    36% {
      transform: rotate(-20deg);
      animation-timing-function: cubic-bezier(0.6, 0, 1, 0.6);
    }
    44% {
      transform: rotate(9deg);
      animation-timing-function: ease-out;
    }
  }
  @keyframes sway {
    from {
      transform: rotate(-7deg);
    }
    to {
      transform: rotate(7deg);
    }
  }
  @keyframes rise {
    0% {
      opacity: 0;
      transform: translateY(26%);
    }
    18%,
    62% {
      opacity: 1;
    }
    88%,
    100% {
      opacity: 0;
      transform: translateY(-18%);
    }
  }
  @keyframes rock {
    0%,
    64%,
    100% {
      transform: rotate(0deg);
    }
    12% {
      transform: rotate(-9deg);
    }
    28% {
      transform: rotate(8deg);
    }
    44% {
      transform: rotate(-5deg);
    }
  }
  @keyframes roll {
    0%,
    46%,
    100% {
      transform: translateY(0);
    }
    12% {
      transform: translateY(-5%);
    }
    24% {
      transform: translateY(1%);
    }
    34% {
      transform: translateY(-3%);
    }
  }
</style>
