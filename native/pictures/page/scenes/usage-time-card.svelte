<script lang="ts">
  import TimeReport from '$lib/components/TimeReport.svelte';
  import type { Conversation } from '$lib/domain';
  import { timeReport } from '$lib/time-report';
  import saved from '../../workspaces/time.json';

  const chats = saved.conversations as unknown as Conversation[];
  const replies = chats[0].messages.filter(({ role }) => role === 'assistant');
</script>

<div class="cards">
  {#each [0, 1, 2, 4] as n (n)}
    <div data-measure={`card/${n}`}>
      <TimeReport report={timeReport([replies[n]])} open={() => {}} />
    </div>
  {/each}
</div>

<style>
  .cards {
    position: absolute;
    left: 20px;
    top: 20px;
    width: 700px;
  }
</style>
