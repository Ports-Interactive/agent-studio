<script module lang="ts">
  export const measures = {
    still: '#still .gauge',
    waiting: '#waiting .gauge',
    measuring: '#measuring .gauge',
    held: '#held .hourglass',
    build: '#build .work',
    tests: '#tests .work',
    game: '#game .work',
    train: '#train .work',
    turn: '#turn svg',
  };
</script>

<script lang="ts">
  import { Flag } from '@lucide/svelte';
  import GaugeMark from '$lib/components/GaugeMark.svelte';
  import HourglassMark from '$lib/components/HourglassMark.svelte';
  import WorkMark from '$lib/components/WorkMark.svelte';
  const colors = { warning: 'var(--warning)', work: 'var(--accent-strong)' };
</script>

<div class="marks">
  <span id="still"><GaugeMark size={14} /></span>
  <span id="waiting" style:color={colors.warning}><GaugeMark reading="waiting" /></span>
  <span id="measuring" style:color={colors.work}><GaugeMark reading="measuring" /></span>
  <span id="held" style:color={colors.warning}><HourglassMark /></span>
  {#each ['build', 'tests', 'game', 'train'] as const as kind (kind)}
    <span id={kind} style:color={colors.work}><WorkMark {kind} /></span>
  {/each}
  <span id="turn" style:color="var(--text-muted)"><Flag size={14} /></span>
</div>

<style>
  .marks {
    position: absolute;
    top: 24px;
    left: 24px;
    display: flex;
    gap: 26px;
  }
  span {
    display: flex;
  }
</style>
