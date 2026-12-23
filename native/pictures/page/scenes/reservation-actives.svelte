<script module lang="ts">
  import data from '../../workspaces/reservations-cards.json';
  const cards = Object.keys(data.underWay).map((name) => [name, `#${name} .pc-active`]);
  const rivers = '00000000-0000-4000-8000-000000000005';
  export const measures = {
    ...Object.fromEntries(cards),
    [`build/build/fact/3/${rivers}`]: '#build dd .pc-chat',
    'build/build/reservations': '#build .icon-button',
  };
</script>

<script lang="ts">
  import PcActiveCard from '$lib/components/PcActiveCard.svelte';
  import { pcActive, pcName, pcSnapshotSchema } from '$lib/pc-reservations';
  const chats = new Map(data.conversations.map(({ id, title }) => [id, title]));
  const title = (id: string) => pcName(id, (id) => chats.get(id) ?? 'Another chat');
  const stands = (state: object) => pcSnapshotSchema.parse({ reservations: [], ...state });
</script>

{#each Object.entries(data.underWay) as [name, { chat, state }], at (name)}
  <div
    id={name}
    style:left={`${24 + (at % 3) * 444}px`}
    style:top={`${16 + Math.floor(at / 3) * 390}px`}
  >
    <PcActiveCard
      items={pcActive(stands(state), chat)}
      {title}
      opens={(id) => chats.has(id)}
      open={() => {}}
      openReservations={() => {}}
    />
  </div>
{/each}

<style>
  div {
    position: absolute;
    width: 420px;
  }
</style>
