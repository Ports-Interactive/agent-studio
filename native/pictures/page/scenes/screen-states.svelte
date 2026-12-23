<script module lang="ts">
  export const measures = {
    offline: '.place.offline',
    fails: '.place.fails',
    opens: '.place.opens',
    'screen/offline': '.setup-hint',
    'screen/error': '.screen-error',
  };
</script>

<script lang="ts">
  import ScreenView from '$lib/components/ScreenView.svelte';
  import type { ScreenSummary } from '$lib/screens';
  const nothing = () => {};
  const summary = {
    ...{ id: 'known', revision: 1, title: 'Builds of every branch', project: '/home/me/bluevox' },
    ...{ description: 'What each of them prints', folder: '/home/me/bluevox' },
  } as ScreenSummary;
</script>

{#each ['offline', 'fails', 'opens'] as id (id)}
  <div class="place {id}">
    <ScreenView
      environmentId="here"
      {id}
      summary={id === 'offline' ? summary : undefined}
      computerName={id === 'offline' ? 'Laptop' : 'Desktop'}
      online={id !== 'offline'}
      chat={nothing}
      deleted={nothing}
    />
  </div>
{/each}

<style>
  .place {
    display: flex;
    height: 220px;
    background: var(--bg-sidebar);
  }
</style>
