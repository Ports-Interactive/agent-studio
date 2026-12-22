<script module lang="ts">
  import settings from '$lib/components/SettingsPage.svelte?raw';
  import { stylesOf } from '../styles';
  import { pretendDesktop } from '../transport';

  pretendDesktop();
  document.head.append(
    Object.assign(document.createElement('style'), { textContent: stylesOf(settings) }),
  );
  export const measures = {
    minimize: '[aria-label="Minimize window"]',
    maximize: '[aria-label="Maximize window"]',
    close: '[aria-label="Close window"]',
    title: '.page-title',
    notes: 'summary',
  };
</script>

<script lang="ts">
  import AppUpdates from '$lib/components/AppUpdates.svelte';
  import WindowTitlebar from '$lib/components/WindowTitlebar.svelte';
  import type { AppUpdateStatus } from '$lib/app-updates';

  const own = { currentVersion: '1.5.10', repliesRunning: false } as const;
  const cards: Record<string, AppUpdateStatus> = {
    current: { ...own, phase: 'current' },
    downloading: { ...own, phase: 'downloading', version: '2.0.0', downloaded: 42, total: 100 },
    ready: {
      ...own,
      ...{ phase: 'ready', version: '2.0.0', channel: 'beta' },
      notes: 'A window of its own.\n\nChats open where you left them.',
    },
    failed: { ...own, phase: 'failed', message: 'Could not reach the release server.' },
    blocked: { ...own, phase: 'ready', version: '2.0.0', repliesRunning: true },
    unavailable: { ...own, phase: 'unavailable', message: 'Development builds do not update.' },
  };
</script>

<!-- On the window's own surface, as the app's shell has it. -->
<main class="main-area bar"><WindowTitlebar title="Settings" onerror={() => {}} /></main>
<div class="cards">
  {#each Object.entries(cards) as [name, status]}
    <div class="settings-sections" data-measure={name}>
      <AppUpdates {status} restart={async () => {}} />
    </div>
  {/each}
</div>

<style>
  .bar.bar {
    display: block;
    position: absolute;
    left: 0;
    top: 0;
    width: 900px;
    height: auto;
    background: var(--bg-sidebar);
  }
  .cards {
    position: absolute;
    left: 24px;
    top: 60px;
    width: 852px;
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-items: start;
    gap: 16px;
  }
</style>
