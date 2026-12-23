<script module lang="ts">
  import data from '../../workspaces/reservations-cards.json';
  const cards = Object.keys(data.holds).map((name) => [name, `#${name} .pc-hold`]);
  export const measures = {
    ...Object.fromEntries(cards),
    'computer/holder': '#computer .pc-holder .pc-chat',
    'computer/work/0/chat': '#computer .pc-work li .pc-chat',
    'computer/reservations': '#computer .text-button',
  };
</script>

<script lang="ts">
  import PcHoldCard from '$lib/components/PcHoldCard.svelte';
  import { pcHold, pcName, pcSnapshotSchema } from '$lib/pc-reservations';
  const chats = new Map(data.conversations.map(({ id, title }) => [id, title]));
  const title = (id: string) => pcName(id, (id) => chats.get(id) ?? 'Another chat');
  const stands = (state: object) => pcSnapshotSchema.parse({ reservations: [], ...state });
</script>

{#each Object.entries(data.holds) as [name, { chat, state }], at (name)}
  {@const hold = pcHold(stands(state), chat, title)}
  <div
    id={name}
    style:left={`${24 + (at % 2) * 764}px`}
    style:top={`${16 + Math.floor(at / 2) * 310}px`}
  >
    {#if hold}<PcHoldCard
        {hold}
        self={chat}
        {title}
        opens={(id) => chats.has(id)}
        open={() => {}}
        openReservations={() => {}}
      />{/if}
  </div>
{/each}

<style>
  div {
    position: absolute;
    width: 740px;
  }
</style>
